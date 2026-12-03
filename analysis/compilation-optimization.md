# WOLFRS Compilation Optimization Strategy

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Concrete compilation-time levers: pipelining, linker selection, proc-macro chokepoint mitigation, and codegen tuning
> Last reviewed: 2026-12-04

## Purpose

Documents verified compilation bottlenecks in Rust builds ([research.md](./research.md) §10, §16) and the exact optimizations WOLFRS applies without compromising correctness or Cargo compatibility.

## Scope

Covers `.rmeta` pipelining, linker selection (`rust-lld`, `mold`, `wild`), `build-dir` isolation, immutable-dependency cacheability, and diagnostic profiling (`wolfrs analyze`).

---

## Design

### 1. Primary Optimization Levers
1. **Early Critical-Path & `proc-macro` Prioritization:** Prioritize root `proc-macro` and shared macro crates (`syn`, `serde_derive`) at the front of the DAG queue ([scheduler-design.md](./scheduler-design.md)).
2. **Fast Linkers (`[build] linker = "auto"`):**
   - Linux `x86_64`: `rust-lld` default (Rust 1.90+), with verified opt-in detection for `mold` and `wild` (automatically falling back from `wild` to `lld`/`mold` on LTO release builds if needed).
   - Windows: `lld-link` / MSVC `link.exe`.
   - macOS: Apple `ld_prime`.
3. **Immutable Dependency Caching (`wolfrs-cache`):** Disable `-C incremental` strictly for immutable `crates.io`/registry dependencies so `.rmeta`/`.rlib` outputs can be cached across workspaces ([incremental-builds.md](./incremental-builds.md)).
4. **Adaptive Concurrency (`WolfPilot`):** Avoid L3 cache thrashing and swap storms that degrade total build wall-clock time on memory-constrained systems.
5. **Bottleneck Visibility (`wolfrs analyze`):** Surfaces exact `proc-macro` wait times, linker duration vs. `rustc` duration, and cache miss reasons.

---

## Dependencies

- [build-engine.md](./build-engine.md)
- [scheduler-design.md](./scheduler-design.md)
- [incremental-builds.md](./incremental-builds.md)

## Related Documents

- [build-cache.md](./build-cache.md)
- [benchmarking.md](./benchmarking.md)

## Open Questions

None.
