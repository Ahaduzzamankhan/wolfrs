# WolfPilot Adaptive Resource Controller Design

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Live memory/CPU-aware compilation concurrency controller (`fast`, `balanced`, `low-resource`)
> Last reviewed: 2026-12-04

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

### 3. Dynamic Jobserver Token Withholding
Unlike Cargo's static `-j` pool, `WolfPilot` owns the GNU jobserver pipe/semaphore (`jobserver` crate). When memory pressure rises, `WolfPilot` temporarily withholds returned tokens rather than immediately re-issuing them—gracefully draining active `rustc` concurrency down without aborting in-flight compilations.

---

## Dependencies

- `sysinfo` (targeted `RefreshKind` polling), `jobserver`, `rusqlite`
- [resource-management.md](./resource-management.md)
- [scheduler-design.md](./scheduler-design.md)

## Related Documents

- [observability.md](./observability.md) — Strictly local telemetry storage rules
- [benchmarking.md](./benchmarking.md) — Low-memory and large-workspace test protocols

## Open Questions

See `OQ-02` in [open-questions.md](./open-questions.md) (empirical tuning thresholds via Phase 9 benchmarks).
