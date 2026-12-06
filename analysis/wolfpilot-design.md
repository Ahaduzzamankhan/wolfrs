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

### 3. Dynamic Jobserver Token Withholding
Unlike Cargo's static `-j` pool, `WolfPilot` owns the GNU jobserver pipe/semaphore (`jobserver` crate). When memory pressure rises, `WolfPilot` temporarily withholds returned tokens rather than immediately re-issuing them—gracefully draining active `rustc` concurrency down without aborting in-flight compilations.

---

### 4. Implementation Status (Phase 9)
Implemented: `sysinfo` host sampling, cgroup v2/v1 limit parsing, the pressure classifier and token state machine, SQLite `crate_profiles.sqlite`, a `RUSTC_WRAPPER` admission gate with an atomic slot-file pool, and `PATH`-only `rust-lld`/`mold`/`wild` detection.

Not implemented (honest gaps):

- WOLFRS does **not** host its own GNU `make` jobserver pipe/windows named semaphore. Admission is an independent slot pool wrapping each `rustc` launch, while Cargo's internal jobserver continues to govern unit scheduling. Withholding therefore drains concurrency at the wrapper boundary, not by retaining returned jobserver tokens.
- `low-resource` uses a slot cap of `min(4, cores/2)` and does not change process priority (`nice +10` / `BELOW_NORMAL`).
- The acceptance benchmark (profiles vs static `cargo -j` on low-RAM and multi-core hosts) is not run in this environment; pressure behaviour is covered by simulated snapshots via `WOLFRS_PILOT_MEMORY_OVERRIDE`.
- Telemetry is strictly local SQLite; a packet-capture audit of the "no outbound traffic" claim is not automated.

## Dependencies

- `sysinfo` (targeted `RefreshKind` polling), `jobserver`, `rusqlite`
- [resource-management.md](./resource-management.md)
- [scheduler-design.md](./scheduler-design.md)

## Related Documents

- [observability.md](./observability.md) — Strictly local telemetry storage rules
- [benchmarking.md](./benchmarking.md) — Low-memory and large-workspace test protocols

## Open Questions

See `OQ-02` in [open-questions.md](./open-questions.md) (empirical tuning thresholds via Phase 9 benchmarks).
