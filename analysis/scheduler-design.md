# WOLFRS Build Scheduler Design

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Unit dependency DAG ordering, critical-path priority scoring, `.rmeta` pipelining, and memory-class admission
> Last reviewed: 2026-12-04

## Purpose

Specifies the DAG scheduling algorithm inside `wolfrs-build` that selects *which* ready compilation unit runs next once `WolfPilot` grants a concurrency/memory token.

## Scope

Applies to Stage 3 native `rustc` orchestration (`FEAT-BUILD-003`) and informs wrapper prioritization in Stage 2.

---

## Design

### 1. Critical-Path & Chokepoint Scoring (`petgraph`)
Rust builds frequently stall behind `proc-macro` crates (`serde_derive`, `tokio-macros`) and deep transitive roots (`syn`, `libc`). Each `Unit` node `u` in the `petgraph::DiGraph` receives a static priority score:

- `critical_depth(u)`: Longest downstream dependency chain time/cost from `u` to root targets.
- `unblock_fanout(u)`: Number of downstream units directly/transitively unblocked when `u` emits `.rmeta` (or finishes linking for `proc-macro` / `build.rs`).
- `mem_class(u)`: `Light` (tiny lib/check), `Medium` (standard `rlib`), `Heavy` (`LTO`, large generics, or historical peak RSS > 1 GiB from `crate_profiles.sqlite`).

### 2. Admission & Pipelining Rules
1. **`.rmeta` Pipelining:** Library units run with `--emit=dep-info,metadata,link`; as soon as `rustc` finishes `.rmeta` emission, downstream library checks/compilations become eligible immediately while upstream LLVM codegen completes.
2. **Memory-Class Co-Scheduling:** Never schedule more `Heavy` units concurrently than `WolfPilot`'s remaining RAM headroom allows; backfill spare CPU cores with `Light` units (`check` / small libraries) to maximize utilization without OOM spikes.

---

## Dependencies

- `petgraph`, `tokio`
- [wolfpilot-design.md](./wolfpilot-design.md)
- [build-engine.md](./build-engine.md)

## Related Documents

- [compilation-optimization.md](./compilation-optimization.md)
- [resource-management.md](./resource-management.md)

## Open Questions

None.
