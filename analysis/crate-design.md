# WOLFRS Crate Design

> Status: Accepted (Design Baseline — No Implementation Yet)
> Scope: Internal crate boundaries, owned types, external dependencies, and public trait interfaces for the 12 WOLFRS crates
> Last reviewed: 2026-12-04

## Purpose

Defines the exact responsibilities, module boundaries, and allowed dependencies of each crate in the 12-crate WOLFRS workspace. *(Consolidates the 18-crate initial draft from [research.md](./research.md) §21.1 without losing any subsystem.)*

## Scope

Covers `crates/wolfrs-*` workspace crates. Follows [rules.md](./rules.md) Section E strictly.

---

## Design

### Crate Breakdown

| Crate | Primary Responsibility | Internal Deps | Key External Crates |
| :--- | :--- | :--- | :--- |
| **`wolfrs-core`** | `PackageId`, `SourceId`, `Sha256Digest`, `Blake3Digest`, `TargetTriple`, `WolfError`, `ExitCode`, normalized paths | None | `thiserror`, `serde`, `url`, `camino` (or `std::path`) |
| **`wolfrs-config`** | Hierarchical config merge (`.wolfrs/config.toml`, `.cargo/config.toml`, `CARGO_*`/`WOLFRS_*`, CLI), credential provider abstraction | `wolfrs-core` | `toml`, `serde`, `directories` |
| **`wolfrs-manifest`** | `Cargo.toml` parser & lossless `toml_edit` mutator, workspace discovery, `Cargo.lock` v3/v4 serializer | `wolfrs-core` | `toml_edit`, `semver`, `serde`, `glob` |
| **`wolfrs-registry`** | `RegistryBackend` trait, `SparseHttpRegistry` (`ETag`/`If-None-Match`), `GitRegistry` (`gix`), `LocalVendorRegistry`, publish/yank API | `wolfrs-core`, `wolfrs-config` | `reqwest`, `rusqlite`, `gix`, `serde_json` |
| **`wolfrs-resolver`** | Cargo v2/v3 MSRV-aware PubGrub solver (isolates `MPL-2.0` `pubgrub`), host/target feature split, `petgraph` DAG | `wolfrs-core`, `wolfrs-manifest`, `wolfrs-registry` | `pubgrub`, `semver`, `petgraph`, `tokio` |
| **`wolfrs-download`** | Bounded HTTP/2 download pool, single-flight deduplication, jittered retry, range resume, streaming SHA-256 + BLAKE3 | `wolfrs-core`, `wolfrs-config`, `wolfrs-registry` | `reqwest`, `rustls`, `tokio`, `sha2`, `blake3` |
| **`wolfrs-store`** | Global BLAKE3 CAS, `cap-std` tar extraction, `std::fs::File::lock`, SQLite WAL refcounts, `MaterializeBackend` (`clonefile`/`hardlink`/`copy`), GC | `wolfrs-core`, `wolfrs-download`, `wolfrs-security` | `cap-std`, `tar`, `flate2`, `blake3`, `sha2`, `rusqlite`, `rayon` |
| **`wolfrs-security`** | `TrustPolicy` evaluator (`Default`/`Trusted`/`Strict`/`Custom`), RustSec advisory sync & match, SPDX license check, `SandboxBackend` | `wolfrs-core`, `wolfrs-manifest`, `wolfrs-config` | `rustsec`, `spdx`, platform sandbox crates |
| **`wolfrs-cache`** | Separated `build-dir` manager, BLAKE3 unit input fingerprinting, local artifact store/restore, `sccache` interop, optional remote cache hook | `wolfrs-core`, `wolfrs-config`, `wolfrs-security` | `blake3`, `rusqlite` |
| **`wolfrs-build`** | Stage 1 Cargo delegation, Stage 2 `WolfPilot` jobserver + `sysinfo` controller, Stage 3 direct `rustc` DAG, linkers, `fmt`/`clippy`/`doc`/`test` | `wolfrs-core`, `wolfrs-config`, `wolfrs-manifest`, `wolfrs-resolver`, `wolfrs-store`, `wolfrs-cache`, `wolfrs-security`, `wolfrs-diagnostics` | `sysinfo`, `jobserver`, `petgraph`, `rusqlite`, `tokio` |
| **`wolfrs-diagnostics`** | Human TTY & `--message-format=json` renderers, PubGrub conflict formatter, `doctor` probes, `analyze` reports | `wolfrs-core` (+ light DTOs from `resolver`/`build`/`security`) | `serde_json`, `tracing` |
| **`wolfrs-cli`** | `main()`, `clap` parser, shell completions, runtime creation, subcommand dispatch, `std::process::exit` | All crates as needed | `clap`, `tokio`, `tracing-subscriber` |

### Key Trait Boundaries
- `RegistryBackend` (`wolfrs-registry`): Decouples resolver/downloader from sparse HTTP, Git, vendor, or offline cache backends.
- `MaterializeBackend` (`wolfrs-store`): Abstracts `clonefile`, `hardlink`, and `copy` projection.
- `SandboxBackend` (`wolfrs-security`): Abstracts Linux Landlock+`seccomp`, macOS Seatbelt, Windows AppContainer/Job Objects, and test mock sandboxes.
- `BuildBackend` (`wolfrs-build`): Abstracts Stage 1 Cargo delegation, Stage 2 `WolfPilot` wrapper, and Stage 3 native `rustc` orchestrator.

---

## Dependencies

- [architecture.md](./architecture.md)
- [dependency-policy.md](./dependency-policy.md)

## Related Documents

- [api-specification.md](./api-specification.md) — Public Rust interfaces across crates
- [rules.md](./rules.md) — Crate boundary & anti-fragmentation rules

## Open Questions

None at crate topology level; internal trait signatures will refine during Phases 1–4.
