# WOLFRS Build Fingerprinting Specification

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Deterministic BLAKE3 unit input keys for rebuild avoidance and `wolfrs-cache` lookup
> Last reviewed: 2026-12-04

## Purpose

Defines the exact cryptographic fingerprint inputs used by `wolfrs-cache` and Stage 3 `wolfrs-build` so stale artifacts are never falsely reused and identical inputs produce reliable cache hits.

## Scope

Covers unit compilation fingerprints (`.rmeta`, `.rlib`, binaries) and `build.rs` invalidation tracking.

---

## Design

### 1. Compilation Unit Fingerprint Inputs (`BLAKE3`)
Because `rustc` has no stable crate ABI across compiler releases, every unit fingerprint hashes a canonical length-prefixed tuple containing:
1. **Compiler Identity:** Exact `rustc -Vv` output (`release`, `commit-hash`, `LLVM version`, `host`).
2. **Target & Profile:** `host_triple`, `target_triple`, `crate_type`, `edition`, `opt-level`, `debuginfo`, `codegen-units`, `lto`, `panic`, `overflow-checks`.
3. **Flags & Features:** Sorted `RUSTFLAGS` / target rustflags, normalized active feature list, `cfg(...)` flags.
4. **Tracked Environment Variables:** All `CARGO_*` and `build.rs`-declared `cargo::rerun-if-env-changed` variables.
5. **Source Content Digest:** Sorted `(relative_path, blake3_digest)` of all files listed in `.d` (`dep-info`) + `Cargo.toml` package slice (content-based via BLAKE3, avoiding mtime flakiness across `git checkout` / CI).
6. **Transitive Dependency Fingerprints:** Ordered `(extern_crate_name, dep_unit_fingerprint, output_rmeta_blake3)` of all upstream dependencies.
7. **Build Script Output Digest:** Deterministic hash of `cargo::rustc-cfg`, `cargo::rustc-env`, `cargo::rustc-link-*` directives and `OUT_DIR` digest when applicable.

### 2. Invalidation Rules
- Any mismatch in inputs `1..7` forces an immediate cache miss and recompilation.
- Unlisted `build.rs` (`cargo::rerun-if-changed` omitted) triggers Cargo-compatible fallback (re-run on any source change in package directory).

---

## Dependencies

- `blake3`
- [build-cache.md](./build-cache.md)

## Related Documents

- [incremental-builds.md](./incremental-builds.md)
- [build-engine.md](./build-engine.md)

## Open Questions

None.
