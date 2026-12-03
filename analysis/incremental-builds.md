# WOLFRS Incremental Builds Strategy

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Separating mutable workspace `-C incremental` from immutable registry dependencies for optimal cacheability and rebuild speed
> Last reviewed: 2026-12-04

## Purpose

Defines how WOLFRS uses `rustc` incremental compilation selectively so workspace edits stay fast without poisoning deterministic cross-project artifact caching (`sccache` / `wolfrs-cache`).

## Scope

Applies to dev/check/test profiles across Stage 2 and Stage 3 build backends.

---

## Design

### 1. Dual-Zone Compilation Policy
`[VERIFIED FACT]` Enabling `-C incremental` globally breaks `sccache` (unless overridden) and inflates `target/` disk usage on immutable third-party crates that never change between workspace edits.

- **Zone A — Mutable Workspace Crates & Local Path Dependencies:**
  - Keep `-C incremental=<build-dir>/incremental` enabled in `dev`, `test`, and `check` profiles (respecting user overrides).
  - Preserves sub-second query-level recompilation on 1-line developer edits.
- **Zone B — Immutable Registry & Pinned Git Crates:**
  - Explicitly omit `-C incremental` when compiling immutable crates sourced from `wolfrs-store` (unless user explicitly forces global incremental).
  - Enables 100% deterministic `.rmeta` and `.rlib` outputs eligible for global sharing in `wolfrs-cache` (and clean `sccache` interop in Stage 2).

### 2. Reproducible Path Remapping
Pass `--remap-path-prefix` for immutable store paths and build directories so debug/path metadata does not cause unnecessary cache misses across workspaces.

---

## Dependencies

- [build-cache.md](./build-cache.md)
- [fingerprinting.md](./fingerprinting.md)

## Related Documents

- [research.md](./research.md) §12 & §13
- [compilation-optimization.md](./compilation-optimization.md)

## Open Questions

None.
