# WOLFRS Cross-Platform Support Specification

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Platform invariants across Windows x86_64, Linux x86_64/ARM64, and macOS ARM64/x86_64
> Last reviewed: 2026-12-04

## Purpose

Documents OS-specific behaviors, path semantics, filesystem linking, locking, linkers, and sandboxing across WOLFRS's 5 Tier-1 target platforms.

## Scope

Covers `x86_64-pc-windows-msvc`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `aarch64-apple-darwin`, and `x86_64-apple-darwin`.

---

## Platform Matrix

| Dimension | Windows (`x86_64-pc-windows-msvc`) | Linux (`x86_64` / `aarch64`) | macOS (`aarch64` / `x86_64`) |
| :--- | :--- | :--- | :--- |
| **Home / Store Path** | `%USERPROFILE%\.wolfrs` (or `WOLFRS_HOME`) | `~/.wolfrs` (or `XDG_CACHE_HOME` / `WOLFRS_HOME`) | `~/Library/Caches/wolfrs` or `~/.wolfrs` (respect `WOLFRS_HOME`) |
| **Path & Naming Rules** | Extended `\\?\` prefix for paths >260 chars; case-insensitive NTFS; reject `CON`, `NUL`, `AUX`, `PRN`, `COM*`, `LPT*` | Case-sensitive; `/` separators | Case-insensitive APFS default (case-preserving) |
| **Materialization** | `CreateHardLinkW` (handle 1024-link `ERROR_TOO_MANY_LINKS` fallback to copy) / ReFS clone | `hardlink` / `FICLONE` / `copy_file_range` | APFS `clonefile` -> `hardlink` -> `fcopyfile` |
| **File Locking** | `std::fs::File::lock` + retry loop for Defender `ERROR_SHARING_VIOLATION` + rename-old self-update | `std::fs::File::lock` (`flock`) | `std::fs::File::lock` (`flock`) |
| **Jobserver Protocol** | Named Windows Semaphore (`--jobserver-auth=<name>`) | POSIX pipe (`--jobserver-auth=r,w`) | POSIX pipe (`--jobserver-auth=r,w`) |
| **Default Linker** | `link.exe` (MSVC) / `lld-link` | `rust-lld` default on x86_64 (Rust 1.90+); opt-in `mold`/`wild` | Apple `ld` / `ld_prime` |
| **Sandbox Backend** | Job Objects + Restricted Token / AppContainer | Landlock LSM (kernel >= 5.13) + `seccomp-bpf` | Seatbelt (`sandbox-exec` profile) |

---

## Dependencies

- [storage-engine.md](./storage-engine.md)
- [installation-engine.md](./installation-engine.md)
- [sandboxing.md](./sandboxing.md)

## Related Documents

- [ci-cd.md](./ci-cd.md) — 5-platform CI runner matrix
- [research.md](./research.md) §19

## Open Questions

None.
