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
Unlike Cargo's static `-j` pool, `WolfPilot` owns the GNU `make` jobserver. `Jobserver::new(jobs)` creates the platform token pool (`jobserver` crate: a pipe with inheritable descriptors on Unix, a named semaphore on Windows) and `Client::configure` publishes it to the `cargo` child, so Cargo joins `WolfPilot`'s pool instead of creating its own. A control thread (`TokenGovernor`) compares live pressure with the withheld budget and moves *returned* tokens into a held set — one token when elevated, half the pool when critical, never the last token — before handing them back as pressure eases. A withheld token is a unit Cargo never schedules, so concurrency drains gracefully without aborting in-flight compilations. Hosting needs no `unsafe` code because the crate performs the descriptor work.

When no pool is installed (non-Unix/Windows targets, or pool creation failure) the `RUSTC_WRAPPER` admission gate still bounds launches and holds a finished compiler's slot for a drain window.

---

### 4. Implementation Status (Phase 9)
Implemented: `sysinfo` host sampling, cgroup v2/v1 limit parsing, the pressure classifier and token state machine, SQLite `crate_profiles.sqlite`, a `RUSTC_WRAPPER` admission gate with an atomic slot-file pool, and `PATH`-only `rust-lld`/`mold`/`wild` detection.

Withholding happens at both boundaries: the hosted jobserver retains Cargo's returned tokens under pressure, and a compiler that finishes while the wrapper holds a slot keeps it for a drain window (40 ms elevated, 120 ms critical) so the running wave drains. `build.process-priority = low` runs compilers through `nice +10` when `nice` is found on a trusted absolute `PATH` entry, and `build.linker` selects the linker.

Not implemented (honest gaps):

- Process priority is only lowered on hosts where a trusted `nice` exists; Windows priority classes would need OS APIs excluded by the workspace's `unsafe_code` ban.
- A reproducible baseline exists (`cargo test -p wolfrs-cli --test pilot_benchmark -- --ignored --nocapture`, recorded in [benchmarking.md](./benchmarking.md)), but it runs on an unconstrained 4-core Windows host. A cgroup-capped 4/8 GiB run and release-profile numbers are still open, and on that host both profiles exceed plain `cargo -j` peak RSS because of per-launch wrapper overhead.
- Telemetry is strictly local SQLite; the automated audit proves a telemetry-enabled build opens no connection through a counting proxy, but a full packet capture is not part of CI.

## Dependencies

- `sysinfo` (targeted `RefreshKind` polling), `jobserver`, `rusqlite`
- [resource-management.md](./resource-management.md)
- [scheduler-design.md](./scheduler-design.md)

## Related Documents

- [observability.md](./observability.md) — Strictly local telemetry storage rules
- [benchmarking.md](./benchmarking.md) — Low-memory and large-workspace test protocols

## Open Questions

See `OQ-02` in [open-questions.md](./open-questions.md) (empirical tuning thresholds via Phase 9 benchmarks).
