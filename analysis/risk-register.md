# WOLFRS Risk Register

> Status: Accepted (Living Register)
> Scope: Technical, legal, security, and ecosystem compatibility risks and active mitigations
> Last reviewed: 2026-12-04

## Purpose

Maintains the authoritative cross-project register of technical, security, licensing, and cross-platform risks for WOLFRS, consolidating risks noted in [roadmap.md](./roadmap.md) §5 and [research.md](./research.md) §22.

---

## Active Risk Register

| ID | Risk | Category | Likelihood | Impact | Mitigation & Owner |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **R1** | Stage 3 native `rustc` backend diverges on obscure `build.rs`, `links`, or target spec edge cases | Compatibility | High | High | Staged rollout (`TD-002`): Cargo delegation (MVP) -> `WolfPilot` wrapper (Beta) -> opt-in native backend behind 50-crate parity gate; retain `--backend cargo` fallback (`wolfrs-build`) |
| **R2** | `pubgrub` (`MPL-2.0`) licensing friction with `MIT OR Apache-2.0` binary distribution | Legal / Licensing | Medium | High | Isolate `pubgrub` strictly behind private boundary in `wolfrs-resolver` (`TD-004`); complete formal OSS compliance review (`OQ-05`) before Beta/v1.0 release |
| **R3** | OS build sandboxing breaks legitimate `build.rs` scripts invoking `cc`, `pkg-config`, or host SDKs | Security / UX | High | Medium | Clear policy tiers ([trust-policy.md](./trust-policy.md)): `Default` warns/guides; `Trusted`/`Strict`/`Custom` enforce scoped read paths + `allow_exec`; `wolfrs doctor` surfaces kernel/sandbox readiness |
| **R4** | `WolfPilot` jobserver cannot directly preempt non-jobserver CMake/Ninja subprocesses inside `build.rs` | Performance / RAM | Medium | Medium | Monitor full process-tree RSS via `sysinfo` and throttle *new* `rustc` launches early when `build.rs` children spike RAM (`wolfrs-build`) |
| **R5** | Windows NTFS 1024-hardlink ceiling (`ERROR_TOO_MANY_LINKS`) or Defender `ERROR_SHARING_VIOLATION` breaks store ops | Cross-Platform | Medium | Medium | Automatic copy/ReFS fallback on `ERROR_TOO_MANY_LINKS` + bounded atomic rename retries (`wolfrs-store`) |
| **R6** | `rustc` ABI instability across compiler releases causes silent mismatch if cache keys are incomplete | Correctness | Low | Critical | Key `wolfrs-cache` strictly on full `rustc -Vv` commit hash, host/target triple, profile, `RUSTFLAGS`, and dep ABI hashes ([fingerprinting.md](./fingerprinting.md)) |
| **R7** | Older Linux kernels (`< 5.13`) lack Landlock LSM | Security | Medium | Medium | Fail-closed (`Exit Code 5`) under `Strict` / `fail_closed = true`; clear `wolfrs doctor` diagnostic |

---

## Dependencies

- [roadmap.md](./roadmap.md) §5
- [research.md](./research.md) §22

## Related Documents

- [technical-decisions.md](./technical-decisions.md)
- [open-questions.md](./open-questions.md)

## Open Questions

See `OQ-05` in [open-questions.md](./open-questions.md).
