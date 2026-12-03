# WOLFRS Build Artifact Cache (`wolfrs-cache`)

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Separated `build-dir` vs `target-dir`, deterministic `.rmeta`/`.rlib` caching, integrity verification, and `sccache` interop
> Last reviewed: 2026-12-04

## Purpose

Defines `wolfrs-cache`, caching compiled build outputs deterministically across workspaces and branches while strictly separating compiled artifacts from `wolfrs-store` source packages.

## Scope

Covers local artifact caching (`~/.wolfrs/cache/v1/`), Stage 2 `sccache` interoperability, and cache eviction/poisoning defense. Remote caching is specified in [remote-cache.md](./remote-cache.md).

---

## Design

### 1. `target-dir` vs. `build-dir` Separation
- **`target-dir` (Project-local or configured output):** Final user-facing deliverables (binaries, shared libs, docs, bench executables).
- **`build-dir` (`~/.wolfrs/cache/v1/build-dir/<workspace-hash>/` or configured scratch SSD):** High-churn intermediate objects, `.rmeta`, incremental state, and `OUT_DIR` files.

### 2. Cacheability & `sccache` Interoperability
- **Stage 2:** Detect existing `RUSTC_WRAPPER=sccache` without double-wrapping; disable `-C incremental` on immutable crates when `wolfrs` orchestrates Cargo wrapper flags so `sccache` hit rates improve cleanly.
- **Stage 3 (`wolfrs-cache`):**
  - Caches deterministic `rlib`, `rmeta`, `staticlib`, and `.d` dep-info outputs keyed by BLAKE3 unit fingerprints ([fingerprinting.md](./fingerprinting.md)).
  - Never caches `build.rs` outputs unless verified pure/hermetic (`OQ-03`).
  - Restores cached files via `MaterializeBackend` (hardlink/CoW/copy) after verifying stored BLAKE3 digests against `cache.sqlite` to defeat local cache poisoning.

---

## Dependencies

- `blake3`, `rusqlite`
- [fingerprinting.md](./fingerprinting.md)
- [incremental-builds.md](./incremental-builds.md)

## Related Documents

- [storage-engine.md](./storage-engine.md) — Distinct source CAS
- [remote-cache.md](./remote-cache.md) — Authenticated remote cache protocol

## Open Questions

See `OQ-03` in [open-questions.md](./open-questions.md) (`build.rs` hermeticity caching).
