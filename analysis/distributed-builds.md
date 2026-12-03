# WOLFRS Distributed Builds Architecture

> Status: Draft (P3 Future Research — `FEAT-DIST-001`)
> Scope: Remote build execution protocol addressing `sccache-dist` limitations for large Rust monorepos
> Last reviewed: 2026-12-04

## Purpose

Captures the P3 architectural design for optional distributed Rust compilation (`FEAT-DIST-001`), explicitly scoped for post-v1.0 after Stage 3 native `rustc` orchestration and [remote-cache.md](./remote-cache.md) stabilize.

## Scope

Covers remote unit dispatch, toolchain/sysroot verification, cost-threshold scheduling, and mutual authentication.

---

## Design

### 1. Lessons Applied from `sccache-dist` ([research.md](./research.md) §13.2)
`[VERIFIED FACT]` `sccache-dist` struggles with small-crate network serialization overhead, toolchain/sysroot heterogeneity, `proc-macro`s, and `build.rs` scripts. WOLFRS's future distributed protocol addresses these directly:
1. **Cost-Threshold Offloading (`WolfPilot`):** Never offload tiny crates whose compile time is below estimated upload+RTT latency; keep `.rmeta` checks and tiny leaves local, offloading heavy LLVM codegen units (`Heavy` memory class).
2. **Toolchain Hermeticity:** Workers advertise exact `rustc -Vv` commit hash + target sysroot digest; coordinator rejects mismatched workers cleanly before dispatch.
3. **Hermetic Unit Boundary:** Only pure `rlib` / `rmeta` units with explicit `wolfrs-store` / `OUT_DIR` inputs execute remotely; `build.rs` remains local inside [sandboxing.md](./sandboxing.md).
4. **Mutual Auth & Signed Outputs:** Requires mTLS worker authentication and signed output manifests verified by `wolfrs-cache` before local linking.
5. **Graceful Local Fallback:** Any worker disconnect mid-build automatically reschedules the unit locally.

---

## Dependencies

- [build-engine.md](./build-engine.md) (Stage 3)
- [remote-cache.md](./remote-cache.md)
- [wolfpilot-design.md](./wolfpilot-design.md)

## Related Documents

- [research.md](./research.md) §13.2
- [roadmap.md](./roadmap.md) (M4 Future Research)

## Open Questions

See `OQ-03` in [open-questions.md](./open-questions.md).
