# WOLFRS Build-Time Sandboxing Specification

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: OS-level process isolation for `build.rs` scripts and `proc-macro` `rustc` invocations across Linux, macOS, and Windows
> Last reviewed: 2026-12-04

## Purpose

Specifies `SandboxBackend` in `wolfrs-security` (`FEAT-SEC-002`, `TD-007`), caging arbitrary compile-time execution in `build.rs` and `proc-macro` crates without requiring root privileges or breaking C toolchain invocations (`cc` crate).

## Scope

Covers Linux, macOS, and Windows sandbox backends and their capability mapping from [trust-policy.md](./trust-policy.md).

---

## Design

### 1. Platform Backends (`SandboxBackend`)

| Platform | Mechanism | Filesystem Isolation | Network Isolation | Minimum Requirements |
| :--- | :--- | :--- | :--- | :--- |
| **Linux** | `Landlock` LSM + `seccomp-bpf` | Read-only `/usr`, toolchain sysroot, crate src, `wolfrs-store`; Read-write strictly `OUT_DIR` & scoped temp dir | `seccomp-bpf` blocks `socket(AF_INET/AF_INET6)` (unless `allow_network = true`) | Linux kernel `>= 5.13` for Landlock ABI v1+ |
| **macOS** | Seatbelt (`sandbox-exec` / `sandbox_init` profile) | `(allow file-read*)` scoped to sysroot, SDKs, crate src, store; `(allow file-write*)` strictly to `OUT_DIR` & temp | `(deny network*)` unless `allow_network = true` | macOS supported releases (`wolfrs doctor` verifies profile execution) |
| **Windows** | Job Objects + Restricted Token / AppContainer | Deny write outside `OUT_DIR` & temp; deny read of `%USERPROFILE%\.ssh`, `.aws`, `.git-credentials` | AppContainer network capability omitted unless granted | Windows 10/11 x86_64 |

### 2. Environment Scrubbing & Failure Behavior
- Before spawning `build.rs` (or sandboxed `rustc` loading third-party `proc-macro`s), strip sensitive host environment variables (`AWS_*`, `GITHUB_TOKEN`, `CARGO_REGISTRY_TOKEN`, `WOLFRS_TOKEN`, `SSH_AUTH_SOCK`) unless explicitly listed in `allow_env`.
- Under `Strict` (or `fail_closed = true`), if the host OS lacks required sandbox support (e.g., old Linux kernel `< 5.13`), `wolfrs` aborts with exit code `5` and remediation advice rather than running unsandboxed.
- *Future Research:* WebAssembly (`watt`/Wasmtime) isolation for pure `proc-macro`s remains a P3 exploration ([research.md](./research.md) §17.3).

---

## Dependencies

- [trust-policy.md](./trust-policy.md)
- [cross-platform-support.md](./cross-platform-support.md)

## Related Documents

- [threat-model.md](./threat-model.md) (`T1`)
- [build-engine.md](./build-engine.md) (Stage 3 integration)

## Open Questions

See `OQ-04` in [open-questions.md](./open-questions.md) regarding Stage 2 wrapper vs. Stage 3 native `rustc` sandbox coverage for `proc-macro`s.
