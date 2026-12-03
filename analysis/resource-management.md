# WOLFRS Resource Management Specification

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: CPU thread-pool coordination, memory & cgroup budgeting, file descriptors, and disk space quotas
> Last reviewed: 2026-12-04

## Purpose

Ensures all WOLFRS subsystems (Tokio, Rayon, `wolfrs-download`, `wolfrs-store`, and `rustc`/`lld` subprocesses) share bounded CPU, RAM, file descriptors, and disk quotas without interfering with each other or the host OS.

## Scope

Covers cross-subsystem resource budgets across Windows, Linux (bare-metal and Docker/cgroup), and macOS.

---

## Design

### 1. Coordinated Thread & Memory Budgets
- **Tokio + Rayon + Subprocesses:** During pure download/extract phases, Tokio uses `<= 4–8` async workers and `rayon` uses up to physical cores. During compilation, `rayon` cache/scrub pools yield back to `WolfPilot` so `rustc` LLVM threads (`-C codegen-units`) do not collide with internal worker threads.
- **Linux Cgroup Awareness:** Reads cgroup v2 (`/sys/fs/cgroup/memory.max`, `cpu.max`) and v1 fallbacks so container builds obey container RAM/CPU limits rather than host totals.
- **File Descriptor Bounds:** Caps HTTP/2 pool sockets, concurrent open `.crate` extractions, and SQLite connection counts (`<= 4` pooled handles) to stay safely under default macOS (`256` soft FD) and Linux (`1024` soft FD) limits.
- **Disk Quotas:** `wolfrs-store` and `wolfrs-cache` support configurable `max_size` and `max_age` GC policies (`wolfrs cache gc`).

---

## Dependencies

- [wolfpilot-design.md](./wolfpilot-design.md)
- [system-design.md](./system-design.md)

## Related Documents

- [storage-engine.md](./storage-engine.md)
- [performance-targets.md](./performance-targets.md)

## Open Questions

None.
