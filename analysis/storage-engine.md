# WOLFRS Content-Addressed Storage Engine (`wolfrs-store`)

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Global BLAKE3 CAS layout, cap-std safe tar extraction, SQLite metadata, File::lock concurrency, and GC
> Last reviewed: 2026-12-04

## Purpose

Defines `wolfrs-store`, providing cross-project deduplicated package storage, defense-in-depth archive extraction, and crash-safe concurrent access across Windows, Linux, and macOS.

## Scope

Covers package source storage (`~/.wolfrs/store/v1/`). Compiled build artifact caching is strictly separate in [build-cache.md](./build-cache.md).

---

## Design

### 1. Store Layout & Dual-Hash Role (`TD-003`)
- `archives/sha256/<ab>/<sha256>.crate`: Verified `.crate` tarballs (keyed by authoritative registry SHA-256).
- `blobs/blake3/<ab>/<cd>/<blake3>`: Immutable read-only (`0o444` on Unix) individual extracted source files keyed by BLAKE3.
- `store.sqlite` (WAL mode): Tracks package manifests (`(name, version, sha256)` -> relative path + `blake3` + mode), blob reference counts, and active project GC leases.

### 2. Safe Extraction Pipeline (`cap-std` Confinement)
Historical `tar-rs` / `async-tar` CVEs showed symlink-pivot and `../` traversal risks ([research.md](./research.md) §9.2). Every `.crate` extraction runs inside `spawn_blocking`:
1. Acquire per-package advisory lock (`std::fs::File::lock` — MSRV 1.89+, `TD-005`).
2. Verify `.crate` archive SHA-256 matches index `cksum`.
3. Open a fresh temp staging directory wrapped in `cap_std::fs::Dir`.
4. Stream `flate2` (`zlib-rs`) -> `tar` entries with strict guards:
   - Reject `..`, absolute paths, drive letters, null bytes, and Windows reserved names (`CON`, `NUL`, `AUX`, `PRN`, `COM1..9`, `LPT1..9`).
   - Reject **all** symlinks, hardlinks, FIFOs, and device nodes inside `.crate` archives.
   - Enforce decompression bomb limits (max entry count and max uncompressed byte cap).
5. Hash each file with BLAKE3, move unique blobs into `blobs/blake3/` (with Windows `ERROR_SHARING_VIOLATION` bounded retry), and commit the manifest in `store.sqlite` inside one SQLite transaction.

### 3. Garbage Collection & Scrubbing (`wolfrs cache gc|verify`)
- `gc` acquires an exclusive GC lease lock, preserves all packages linked to active workspace leases or within `--max-age`/`--max-size` policy, and sweeps unreferenced blobs/archives.
- `verify` uses bounded `rayon` workers to recompute BLAKE3 over stored blobs and quarantine/flag corrupted files.

---

## Dependencies

- `cap-std`, `tar`, `flate2`, `blake3`, `sha2`, `rusqlite`, `rayon`, `std::fs::File::lock`
- [download-engine.md](./download-engine.md)

## Related Documents

- [installation-engine.md](./installation-engine.md)
- [threat-model.md](./threat-model.md)
- [cross-platform-support.md](./cross-platform-support.md)

## Open Questions

None.
