# WOLFRS Security Architecture (`wolfrs-security`)

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Defense-in-depth security layers from registry transport to compile-time sandboxing
> Last reviewed: 2026-12-04

## Purpose

Defines the end-to-end security architecture of WOLFRS, enforcing [rules.md](./rules.md) Section G: checksums verify transport integrity, while trust policies, `cap-std` confinement, RustSec auditing, and OS sandboxing govern execution safety.

## Scope

Covers all security controls spanning `wolfrs-registry`, `wolfrs-download`, `wolfrs-store`, `wolfrs-security`, `wolfrs-cache`, and `wolfrs-build`.

---

## Design

### 1. Defense-in-Depth Layers

```mermaid
flowchart TD
    L1["Layer 1: Transport & Registry Scope (HTTPS/rustls, No Fallback Across Registries)"] --> L2["Layer 2: Cryptographic Integrity (SHA-256 cksum + Lockfile Match)"]
    L2 --> L3["Layer 3: Extraction Confinement (cap-std, No Symlinks/Traversal/Bombs, BLAKE3 CAS)"]
    L3 --> L4["Layer 4: Policy & Advisory Gate (RustSec, SPDX Licenses, TrustPolicy)"]
    L4 --> L5["Layer 5: Build-Time OS Sandbox (Landlock/seccomp, Seatbelt, AppContainer)"]
    L5 --> L6["Layer 6: Output & Cache Integrity (BLAKE3 Cache Verify, Secret Redaction)"]
```

### 2. Core Security Invariants
- **Never Trust Build-Time Code:** `build.rs` and `proc-macro`s run during `build`, `check`, `test`, `bench`, `doc`, and `clippy`. All such invocations pass through `wolfrs-security` policy gates first.
- **Fail-Closed Under `Trusted`/`Strict`:** Missing OS sandbox support or unavailable offline RustSec DB in `--ci` under `Strict` aborts cleanly (exit code `5`) rather than silently downgrading protections.
- **Secret Zero-Leakage:** Registry tokens, `Authorization` headers, and SSH credentials are scrubbed from logs, JSON output, error hints, and `crate_profiles.sqlite`.

---

## Dependencies

- [threat-model.md](./threat-model.md)
- [trust-policy.md](./trust-policy.md)
- [sandboxing.md](./sandboxing.md)

## Related Documents

- [supply-chain-security.md](./supply-chain-security.md)
- [research.md](./research.md) §17

## Open Questions

None.
