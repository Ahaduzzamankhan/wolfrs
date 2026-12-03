# WOLFRS System Architecture

> Status: Accepted (Design Baseline — No Implementation Yet)
> Scope: Authoritative high-level architecture, crate layering, data flows, and architectural boundaries for WOLFRS
> Last reviewed: 2026-12-04

## Purpose

Defines the authoritative system architecture of **WOLFRS** (`wolfrs`), translating the verified findings in [research.md](./research.md) into concrete component boundaries, runtime data flows, and staged compilation evolution.

## Scope

Covers the 12-crate Rust workspace, control-plane vs. data-plane separation, security boundaries, and the staged transition from Cargo delegation to native `rustc` orchestration. Detailed crate-level APIs live in [crate-design.md](./crate-design.md) and [api-specification.md](./api-specification.md).

---

## Design

### 1. Architectural Layering (12-Crate Acyclic DAG)

```mermaid
flowchart TD
    CLI["wolfrs-cli (CLI & Process Entry)"] --> Diag["wolfrs-diagnostics"]
    CLI --> Build["wolfrs-build (Orchestrator + WolfPilot)"]
    CLI --> Config["wolfrs-config"]
    CLI --> Manifest["wolfrs-manifest"]
    CLI --> Sec["wolfrs-security"]

    Build --> Resolver["wolfrs-resolver"]
    Build --> Store["wolfrs-store"]
    Build --> Cache["wolfrs-cache"]
    Build --> Sec
    Build --> Diag

    Resolver --> Registry["wolfrs-registry"]
    Resolver --> Manifest
    Resolver --> Core["wolfrs-core"]

    Store --> Download["wolfrs-download"]
    Store --> Sec
    Store --> Core

    Download --> Registry
    Download --> Config
    Download --> Core

    Cache --> Core
    Sec --> Core
    Manifest --> Core
    Config --> Core
    Diag --> Core
```

### 2. Core Architectural Principles

1. **Pure Domain Core:** `wolfrs-core` holds strongly typed identifiers (`PackageId`, `SourceId`, `Sha256Digest`, `Blake3Digest`, `TargetTriple`), `WolfError`, and exit codes (`0..6`) with zero internal `wolfrs-*` dependencies.
2. **UI-Free Libraries:** Only `wolfrs-cli` and `wolfrs-diagnostics` format terminal output or inspect TTY state. Library crates return typed errors and emit structured `tracing` events.
3. **Strict Store vs. Cache Separation:**
   - `wolfrs-store` stores immutable downloaded `.crate` archives and extracted source files (`~/.wolfrs/store/v1/`).
   - `wolfrs-cache` stores target/toolchain-specific compiled build artifacts (`~/.wolfrs/cache/v1/`).
4. **Build-Time Security Boundary:** `wolfrs-security` gates both package admission (RustSec advisories, license policies, source scopes) and compile-time code execution (`build.rs` and `proc-macro` sandboxing).
5. **Staged Compilation Backend:**
   - **Stage 1 (MVP, Phase 8):** `wolfrs-build` hydrates verified dependencies from `wolfrs-store`, enforces pre-build trust policy gates, and delegates compilation to `cargo --offline`.
   - **Stage 2 (Beta, Phases 9–10):** `WolfPilot` interposes as adaptive GNU jobserver + `RUSTC_WRAPPER` + `build-dir` manager while preserving Cargo `build.rs` semantics.
   - **Stage 3 (v1.0+, Phase 10+):** Native `rustc` `.rmeta`-pipelined unit DAG scheduler with direct `wolfrs-cache` integration and OS-sandboxed `build.rs`/`proc-macro` execution.

### 3. End-to-End Request Lifecycle

```mermaid
sequenceDiagram
    participant CLI as wolfrs-cli
    participant Cfg as wolfrs-config
    participant Man as wolfrs-manifest
    participant Res as wolfrs-resolver
    participant DL as wolfrs-download
    participant Sto as wolfrs-store
    participant Sec as wolfrs-security
    participant Bld as wolfrs-build

    CLI->>Cfg: Load merged config (CLI -> Env -> Project -> User)
    CLI->>Man: Parse Cargo.toml + Cargo.lock (v3/v4)
    CLI->>Res: Resolve missing/updated dependency graph
    Res->>DL: Fetch uncached crates (single-flight HTTP/2 + SHA-256)
    DL->>Sto: Stage verified .crate -> cap-std unpack -> BLAKE3 CAS
    CLI->>Sec: Evaluate TrustPolicy & RustSec advisories
    Sec-->>Bld: Approved units + sandbox profile
    Bld->>Sto: Materialize source view (clonefile / hardlink / copy)
    Bld-->>CLI: Build result + WolfPilot telemetry + exit code
```

---

## Dependencies

- Rust toolchain MSRV `1.89.0+`, Edition `2024` (see [dependency-policy.md](./dependency-policy.md)).
- Existing Cargo ecosystem formats (`Cargo.toml`, `Cargo.lock` v3/v4, sparse registry index).

## Related Documents

- [system-design.md](./system-design.md) — Runtime processes, concurrency, state, and disk layout
- [crate-design.md](./crate-design.md) — Individual crate modules, boundaries, and internal traits
- [technical-decisions.md](./technical-decisions.md) — Architectural Decision Records (ADRs)
- [rules.md](./rules.md) — Mandatory coding and architectural rules

## Open Questions

See `OQ-01` through `OQ-04` in [open-questions.md](./open-questions.md).
