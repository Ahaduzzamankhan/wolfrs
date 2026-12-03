# WOLFRS Open Questions (`open-questions.md`)

> Status: Draft (Active Tracking Log)
> Scope: Unresolved architectural, performance, security, and licensing questions requiring Phase 1–14 spikes or reviews
> Last reviewed: 2026-12-04

## Purpose

Tracks every open engineering question referenced across `analysis/` so unresolved trade-offs are explicit, assigned to a roadmap phase, and never quietly guessed.

---

## Active Open Questions

### `OQ-01` — Stage 1/2 Cargo Source Projection Strategy
- **Question:** When delegating compilation to `cargo --offline` in Stage 1/2, is it faster and cleaner to project `wolfrs-store` packages via a temporary `[source]` vendor directory (hardlinked/CoW'd) or directly into `$CARGO_HOME/registry/src`?
- **Affected Docs:** [research.md](./research.md) §23, [installation-engine.md](./installation-engine.md), [build-engine.md](./build-engine.md).
- **Resolution Target:** Phase 7–8 prototype & benchmark.

### `OQ-02` — `WolfPilot` Empirical RAM/CPU Threshold Tuning
- **Question:** What exact memory-headroom percentages (`15%`/`25%`/`50%`), polling intervals (`250–500 ms`), and hysteresis windows produce optimal wall-clock vs. zero-OOM outcomes on 8 GB and 16 GB developer machines and 4 GB CI containers?
- **Affected Docs:** [wolfpilot-design.md](./wolfpilot-design.md), [performance-targets.md](./performance-targets.md).
- **Resolution Target:** Phase 9 benchmark suite.

### `OQ-03` — Safe Hermetic `build.rs` Caching Boundaries
- **Question:** Can `wolfrs-cache` safely cache outputs of a `build.rs` script if it runs inside an OS sandbox (`Landlock`/`Seatbelt`/`AppContainer`), has network disabled, and all opened read paths are observed and included in the fingerprint?
- **Affected Docs:** [research.md](./research.md) §23, [build-cache.md](./build-cache.md), [distributed-builds.md](./distributed-builds.md).
- **Resolution Target:** Phase 10–11 spike (keep `build.rs` uncached by default until proven sound).

### `OQ-04` — Stage 2 Wrapper vs. Stage 3 Native Sandbox Coverage for `proc-macro`s
- **Question:** In Stage 2 (`RUSTC_WRAPPER` delegating to Cargo), can `wolfrs-security` selectively wrap `rustc` invocations that load third-party `proc-macro` `.so`/`.dll` plugins inside OS sandboxes without breaking Cargo's jobserver or `dep-info` pipes, or does full `proc-macro` sandboxing require Stage 3?
- **Affected Docs:** [sandboxing.md](./sandboxing.md), [build-engine.md](./build-engine.md).
- **Resolution Target:** Phase 11 integration spike.

### `OQ-05` — Formal `pubgrub` (`MPL-2.0`) Binary Distribution Legal Review
- **Question:** Confirm with OSS licensing counsel that shipping dual-licensed `MIT OR Apache-2.0` `wolfrs` binaries linked against unmodified `pubgrub` (`MPL-2.0`) isolated in `wolfrs-resolver` satisfies all compliance obligations cleanly (or whether an `MIT OR Apache-2.0` CDCL solver implementation should replace it before `v1.0.0`).
- **Affected Docs:** [dependency-policy.md](./dependency-policy.md), [technical-decisions.md](./technical-decisions.md) (`TD-004`), [risk-register.md](./risk-register.md) (`R2`).
- **Resolution Target:** Prior to `v0.5.0-beta` / `v1.0.0` binary releases.

---

## Related Documents

- [technical-decisions.md](./technical-decisions.md)
- [roadmap.md](./roadmap.md)
