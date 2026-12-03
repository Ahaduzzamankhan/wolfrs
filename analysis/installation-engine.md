# WOLFRS Installation Engine

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: OS-native file materialization (`clonefile`, `hardlink`, `copy`), binary installs, and Cargo source projection
> Last reviewed: 2026-12-04

## Purpose

Defines how `wolfrs-store` materializes verified packages into project/Cargo-compatible directories with minimal disk I/O (adapting Bun/pnpm strategies safely to Rust), plus `wolfrs install` / `uninstall`.

## Scope

Covers both project dependency hydration (`wolfrs install` / `wolfrs install --project`) and global binary installation (`wolfrs install <crate>`).

---

## Design

### 1. Platform Materialization Backends (`MaterializeBackend`)

| OS / Filesystem | Primary Backend | Fallback Chain | Edge-Case Handling |
| :--- | :--- | :--- | :--- |
| **macOS (APFS)** | `clonefile` (zero-block CoW) | `hardlink` -> `fcopyfile` | CoW isolates accidental local edits automatically |
| **Linux** | `hardlink` (same mount) or `FICLONE` (Btrfs/XFS) | `copy_file_range` / `std::fs::copy` | Cross-mount `~/.wolfrs` vs workspace auto-falls back to copy |
| **Windows (NTFS/ReFS)** | `CreateHardLinkW` (NTFS) / ReFS block clone | `std::fs::copy` | Handles NTFS **1024 hardlink limit** (`ERROR_TOO_MANY_LINKS`) by copying/sharding; supports `\\?\` long paths |

### 2. Two Modes of `wolfrs install`
1. **Project Hydration Mode (`wolfrs install` / `--project`):** Resolves `Cargo.lock` / `Cargo.toml`, downloads missing crates via `wolfrs-download`, unpacks into `wolfrs-store`, and materializes a Cargo-compatible offline source tree (projected for Stage 1/2 Cargo delegation or direct Stage 3 reads) without compiling.
2. **Binary Install Mode (`wolfrs install <crate>` / `--path .` / `--git ...`):** Builds binary targets after `wolfrs-security` trust policy check and installs executables atomically into `~/.wolfrs/bin` (or `--root`), tracking installed receipts for `wolfrs uninstall`. On Windows, handles updating an in-use executable via rename-old + replace.

---

## Dependencies

- [storage-engine.md](./storage-engine.md)
- [build-engine.md](./build-engine.md)
- [trust-policy.md](./trust-policy.md)

## Related Documents

- [cross-platform-support.md](./cross-platform-support.md)
- [compatibility-matrix.md](./compatibility-matrix.md)

## Open Questions

See `OQ-01` in [open-questions.md](./open-questions.md) (evaluating `$CARGO_HOME/registry/src` hardlinks vs. isolated `[source]` vendor directory projection for Stage 1/2).
