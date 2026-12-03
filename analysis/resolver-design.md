# WOLFRS Dependency Resolver Design

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: PubGrub CDCL solver, Cargo Resolver v2/v3 MSRV-aware feature unification, speculative prefetching, and DAG output
> Last reviewed: 2026-12-04

## Purpose

Defines `wolfrs-resolver`, which computes deterministic, Cargo-compatible dependency and feature graphs with clear PubGrub conflict explanations.

## Scope

Covers SemVer matching, `pubgrub` isolation (`TD-004`), Resolver v2/v3 feature splitting, `links` uniqueness, and `petgraph` DAG construction.

---

## Design

### 1. Resolution Pipeline

```mermaid
flowchart TD
    In["Workspace Manifests + Target Triples + MSRV"] --> Lock{"Cargo.lock Valid?"}
    Lock -- "Yes (--locked / clean)" --> Verify["Verify Features, Checksums & MSRV"]
    Lock -- "No / wolfrs add|update" --> Solver["PubGrub CDCL Solver (pubgrub isolated)"]
    Solver <--> Prefetch["Bounded Concurrent Sparse Index Prefetcher"]
    Solver -- "Conflict" --> Explain["Derivation Conflict Tree -> wolfrs-diagnostics"]
    Solver -- "Solved" --> Features["Resolver v2/v3 Host vs Target vs Dev Feature Split"]
    Features --> Links["Check Unique 'links' Keys + Non-Cyclic Normal Edges"]
    Links --> Graph["ResolvedGraph (petgraph DiGraph)"]
```

### 2. Cargo Semantics & `pubgrub` Integration
- **`MPL-2.0` Isolation (`TD-004`):** All `pubgrub` crate types (`DependencyProvider`, `Range`, `Incompatibility`) remain strictly private inside `wolfrs-resolver`.
- **MSRV-Aware Ordering (Resolver v3):** When `rust-version` is declared (or Edition 2024 default applies), candidates whose index `rust_version` exceeds the target MSRV are deprioritized (fallback mode) rather than selected unconditionally.
- **Feature Unification (Resolver v2/v3):** Separates feature sets across normal target edges, host edges (`build-dependencies`, `proc-macro`), and `dev-dependencies` (enabled only for workspace test/bench/example builds). Evaluates `[target.<cfg>.dependencies]` per target triple.
- **Yanked Crates:** Existing pinned yanked versions in `Cargo.lock` remain resolvable (with audit warning) until `wolfrs update`; new resolutions skip yanked versions unless `--precise` pins them.

### 3. Speculative Index Prefetching (`FEAT-RES-002`)
When PubGrub inspects a crate's dependency list, uncached transitive crate names are queued to a bounded Tokio semaphore (`max_concurrent_index_fetches`, default `16`) to fetch sparse index JSON files concurrently—never downloading `.crate` tarballs speculatively.

---

## Dependencies

- `pubgrub` (`MPL-2.0`), `semver`, `petgraph`, `tokio`
- [manifest-specification.md](./manifest-specification.md)
- [registry-specification.md](./registry-specification.md)

## Related Documents

- [lockfile-specification.md](./lockfile-specification.md)
- [diagnostics.md](./diagnostics.md) — PubGrub conflict explanation rendering

## Open Questions

None.
