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

## Dependencies

- `criterion` (dev-dependency only), OS cgroup/Job Object measurement harness
- [performance-targets.md](./performance-targets.md)

## Related Documents

- [roadmap.md](./roadmap.md) §3.2
- [wolfpilot-design.md](./wolfpilot-design.md)

## Open Questions

None.
