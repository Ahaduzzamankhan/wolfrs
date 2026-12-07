# WolfPilot Adaptive Resource Controller Design

> Status: Implemented (Phase 9) — `wolfrs-build::pilot`
> Scope: Live memory/CPU-aware compilation concurrency controller (`fast`, `balanced`, `low-resource`)
> Last reviewed: 2026-12-06

## Purpose

Defines **WolfPilot**, WOLFRS's adaptive compilation and resource controller, designed to prevent OOM thrashing, laptop UI freezes, and L3/memory oversubscription during parallel Rust builds.

## Scope

Covers telemetry collection (`sysinfo` + cgroups), scheduling profiles, dynamic jobserver token modulation, and local crate RSS profiling.

---

## Design

### 1. Control Loop Architecture

```mermaid
flowchart TD
    Sys["sysinfo Telemetry (250-500 ms): Free RAM, Swap, CPU Load, Child RSS"] --> Cgroup["Container Cgroup v1/v2 Quota Check (memory.max / cpu.max)"]
    Cgroup --> Budget["WolfPilot Policy Evaluator (fast / balanced / low-resource)"]
    Hist["crate_profiles.sqlite (Historical Peak RSS per Crate)"] --> Budget
    Budget -->|"Grant / Withhold Tokens"| JS["GNU Make Jobserver + Ready Queue"]
    JS --> Procs["rustc / lld / cc Child Processes"]
```

### 2. Scheduling Profiles

| Profile | CPU Target | Memory Guardrail | Process Priority |
| :--- | :--- | :--- | :--- |
| **`fast`** | Up to effective physical+SMT cores | Throttle heavy launches if free+reclaimable RAM < 15% or swap-in active | Normal |
| **`balanced`** *(Default)* | ~75–90% cores (leaves IDE/UI headroom) | Throttle if free RAM < 25% or active build RSS > 70% available | Normal |
| **`low-resource`** | `max(1, floor(cores * 0.5))`, capped `<= 4` | Hard 50% RAM cap; serialize LTO/heavy codegen units | `nice +10` (Unix) / `BELOW_NORMAL` (Windows) |

### 3. Dynamic Token Withholding
The `jobserver` crate exposes no way to publish a client's auth string to children without unsafe fd handling, so `WolfPilot` does not host its own GNU `make` jobserver; Cargo keeps its own jobserver. Withholding happens at the admission boundary instead: the `RUSTC_WRAPPER` slot pool shrinks with live pressure and holds a finished compiler's slot for a drain window (40 ms elevated, 120 ms critical) so the running wave drains without aborting in-flight compilations. `build.process-priority = low` runs compilers through `nice +10` when `nice` is found on a trusted absolute `PATH` entry.

---

### 4. Implementation Status (Phase 9)
Implemented: `sysinfo` host sampling, cgroup v2/v1 limit parsing, the pressure classifier and token state machine, SQLite `crate_profiles.sqlite`, a `RUSTC_WRAPPER` admission gate with an atomic slot-file pool, and `PATH`-only `rust-lld`/`mold`/`wild` detection.

A parent-side watch thread re-samples pressure every 500 ms for the lifetime of the `cargo` invocation and rewrites the granted slot count into the pilot state directory. Every compiler launch reads that budget, so concurrency tightens mid-build (and recovers one slot at a time) without waiting for the next command.

Withholding happens at the admission boundary: the `RUSTC_WRAPPER` slot pool shrinks with live pressure and holds a finished compiler's slot for a drain window (40 ms elevated, 120 ms critical) so the running wave drains. `build.process-priority = low` runs compilers through `nice +10` when `nice` is found on a trusted absolute `PATH` entry; on Windows the child is created with `BELOW_NORMAL_PRIORITY_CLASS` through the safe `CommandExt::creation_flags` API, so no `unsafe` block and no auxiliary binary is required. `build.linker` selects the linker.

Remaining gaps (honest):

- The baseline in [benchmarking.md](./benchmarking.md) now includes release-profile and simulated-critical runs on a 4-core/7.9 GiB Windows host. A real 4/8 GiB cgroup-capped run and a large real-world workspace are still open; the simulated-critical run uses `WOLFRS_PILOT_MEMORY_OVERRIDE`.
- Release builds show `WolfPilot` peaks below plain `cargo -j`; debug builds still exceed it because every launch runs under a second `wolfrs` process (the same Stage 2 cost `sccache` carries).
- Telemetry is strictly local SQLite; the automated audit proves a telemetry-enabled build opens no connection through a counting proxy, but a full packet capture is not part of CI.

## Dependencies

- `sysinfo` (targeted `RefreshKind` polling), `rusqlite`
- [resource-management.md](./resource-management.md)
- [scheduler-design.md](./scheduler-design.md)

## Related Documents

- [observability.md](./observability.md) — Strictly local telemetry storage rules
- [benchmarking.md](./benchmarking.md) — Low-memory and large-workspace test protocols

## Open Questions

See `OQ-02` in [open-questions.md](./open-questions.md) (empirical tuning thresholds via Phase 9 benchmarks).
