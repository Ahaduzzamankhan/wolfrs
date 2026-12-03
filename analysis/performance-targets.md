# WOLFRS Performance Targets & Engineering Budgets

> Status: Proposed (Design Baseline — No Unverified Claims)
> Scope: Measurable performance goals, startup latency budgets, memory ceilings, and regression thresholds
> Last reviewed: 2026-12-04

## Purpose

Establishes concrete, testable engineering targets and resource budgets to guide implementation and CI regression detection. **These are engineering targets to be validated by [benchmarking.md](./benchmarking.md)—not measured claims.**

## Scope

Covers CLI startup, dependency resolution, downloads, store materialization, and `WolfPilot` memory control.

---

## Target Matrix (To Be Verified via `benches/`)

| Subsystem | Metric | Engineering Target | Baseline Reference |
| :--- | :--- | :--- | :--- |
| **CLI Cold Startup** | `--help` / `--version` wall time | `< 20 ms` | Zero config/SQLite/network init |
| **Sparse Index Warm Check** | `If-None-Match` -> `304` batch check | Bounded HTTP/2 multiplexing (`<= 1` TLS handshake per host) | Measured vs. `cargo update --dry-run` |
| **Concurrent Downloads** | Duplicate requests in workspace | `1` HTTP GET per `(registry, crate, ver)` (100% single-flight dedup) | Measured via chaos mock server |
| **Warm Project Install** | `wolfrs install --project` (CAS hit) | Zero network bytes; zero byte copies on `clonefile`/`hardlink` mounts | Measured vs. cold extract |
| **Disk Footprint** | Multi-project shared dependencies | Single physical copy of identical file blobs across same-FS projects | Measured via allocated FS blocks |
| **WolfPilot Low-Resource** | 4 GB RAM cgroup heavy workspace build | `0` OOM kills; peak RSS stays below configured RAM guardrail | Measured vs. static `cargo -j` |
| **Telemetry Overhead** | `WolfPilot` `sysinfo` polling loop | `< 1%` CPU overhead | Measured in Criterion/E2E harness |

### Non-Negotiable Constraints
- Never regress correctness, SHA-256 verification, `cap-std` tar safety, or `Cargo.lock` determinism to hit a target.
- Any PR modifying hot paths (`wolfrs-resolver`, `wolfrs-download`, `wolfrs-store`, `wolfrs-build`) must run regression benchmarks before merge.

---

## Dependencies

- [benchmarking.md](./benchmarking.md)
- [resource-management.md](./resource-management.md)

## Related Documents

- [research.md](./research.md) §8–16
- [rules.md](./rules.md) Section J

## Open Questions

See `OQ-02` in [open-questions.md](./open-questions.md).
