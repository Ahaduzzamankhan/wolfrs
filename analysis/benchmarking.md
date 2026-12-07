# WOLFRS Benchmarking Specification

> Status: Proposed (Design Baseline — No Benchmarks Executed Yet)
> Scope: Reproducible microbenchmarks (`criterion`) and end-to-end macrobenchmarks comparing WOLFRS against Cargo and sccache
> Last reviewed: 2026-12-04

## Purpose

Defines the reproducible benchmarking methodology required by [rules.md](./rules.md) Section J and [roadmap.md](./roadmap.md) §3.2 so all performance statements are backed by transparent, repeatable measurements.

## Scope

Covers `benches/` Criterion suites and isolated end-to-end macrobenchmark harnesses across Linux, macOS, and Windows.

---

## Design

### 1. Required Benchmark Scenarios (10 Core Workloads)
1. **Cold Dependency Install:** Empty store/cache, local mirror or rate-limited HTTP/2 mock registry (`100` crates).
2. **Warm Dependency Install:** Populated `wolfrs-store` / Cargo cache, fresh workspace target dir.
3. **Offline Install:** `--offline --frozen` zero-network hydration.
4. **Cold Compilation:** Clean build of pinned open-source fixtures (`ripgrep`, `tokio`, `axum`, synthetic 100-crate workspace).
5. **Incremental Compilation:** Single-line edit inside a workspace binary crate (`check` and `build`).
6. **Large Workspace Compilation:** 50+ member workspace with shared `proc-macro`s (`serde`, `tokio`).
7. **Low-Memory Compilation:** Linux cgroup v2 `memory.max = 4G` (or constrained VM) comparing `WolfPilot` (`low-resource` / `balanced`) vs. `cargo build`.
8. **Concurrent Downloads:** 50–100 concurrent crate requests testing HTTP/2 multiplexing + single-flight deduplication.
9. **Build Cache Hit Rate:** Cross-branch / cross-directory clean rebuilds comparing `wolfrs-cache`, `cargo`, and `cargo + sccache`.
10. **Disk Usage:** Total allocated filesystem blocks (`stat` / `du` / NTFS allocated size) across 5 workspaces sharing common crates.

### 2. Mandatory Telemetry Recorded Per Run
- Wall-clock duration (median, p95, stddev across `>= 5` warm / `>= 3` cold iterations).
- Peak RSS (`maxrss` / Windows Job Object `PeakJobMemoryUsed`).
- CPU utilization % (user + system).
- Network bytes sent/received and HTTP request count.
- Disk read/write bytes and allocated store/cache size.
- Cache hit ratio % and peak concurrent `rustc` process count.

### 3. Reproducibility & Anti-Bias Rules
- Pin exact fixture commits, Rust toolchain (`rust-toolchain.toml`), OS/kernel/CPU/RAM specs, and `Cargo.lock`.
- Drop OS page cache where measuring cold disk I/O (or explicitly state warm-page-cache conditions).
- Never publish unverified estimates as measured results.

---

### 4. Recorded `WolfPilot` Baseline (Phase 9)

Harness: `crates/wolfrs-cli/tests/pilot_benchmark.rs`, run with
`cargo test -p wolfrs-cli --test pilot_benchmark -- --ignored --nocapture`.
It generates a workspace of 8 independent path libraries (250 codegen units
each), cleans `target/` between runs, and reports wall time plus the peak
summed RSS of the whole build process tree (20 ms `sysinfo` sampling).

Run 2026-12-07 on Windows, Intel i5-6500 (4 cores / 4 threads), 7.9 GiB RAM,
`1.89.0`, warm page cache, `--quiet` builds:

| Configuration | Wall (s) | Peak tree RSS (MiB) |
| :--- | ---: | ---: |
| `cargo build -j 4` (debug) | 1.52 | 109.4 |
| `wolfrs low-resource` (debug) | 6.19 | 145.9 |
| `wolfrs fast` (debug) | 2.12 | 148.7 |
| `cargo build -j 4` (release) | 1.82 | 187.2 |
| `wolfrs low-resource` (release) | 5.43 | 150.0 |
| `wolfrs fast` (release) | 2.37 | 152.7 |
| `wolfrs low-resource`, critical (debug) | 5.40 | 142.8 |

The critical row runs with `WOLFRS_PILOT_MEMORY_OVERRIDE=104857600:4294967296`
(100 MiB free of 4 GiB), the same signal a memory-capped cgroup produces.

Interpretation, stated honestly:

- In release builds both profiles stay below plain `cargo -j 4` peak RSS
  (150.0 / 152.7 MiB vs 187.2 MiB, about 20% lower), which is the first
  measurement on this host showing the intended peak-RAM control. The cost is
  wall time: `low-resource` caps the pool at two compilers on four cores.
- Debug builds still peak above `cargo -j 4` because every compiler launch runs
  under a second `wolfrs` process (debug-binary RSS plus one SQLite open per
  crate). That wrapper overhead is a Stage 2 cost, as with `sccache`.
- The critical run shrinks admission to one compiler but only moves peak RSS
  slightly (142.8 vs 145.9 MiB) because this fixture's crates are uniform in
  size; peak control shows up when a few heavy units dominate, which the
  per-crate history is designed to catch.
- Still open: a real 4/8 GiB cgroup run (needs Linux or a Job Object limit), a
  large real-world workspace, and recording whether the live 500 ms budget
  decays fast enough on a genuinely thrashing machine.

## Dependencies

- `criterion` (dev-dependency only), OS cgroup/Job Object measurement harness
- [performance-targets.md](./performance-targets.md)

## Related Documents

- [roadmap.md](./roadmap.md) §3.2
- [wolfpilot-design.md](./wolfpilot-design.md)

## Open Questions

None.
