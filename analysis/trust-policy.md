# WOLFRS Trust Policy Specification

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Formal rules for `Default`, `Trusted`, `Strict`, and `Custom` policies governing registries, advisories, licenses, and build execution
> Last reviewed: 2026-12-04

## Purpose

Defines the exact semantics of `wolfrs-security` trust policies (`FEAT-SEC-001`), replacing implicit unsandboxed execution with explicit, auditable developer and CI controls.

## Scope

Covers CLI flag `--trust-policy`, `[security]` in `.wolfrs/config.toml`, and `wolfrs-policy.toml` (`Custom`). **Untrusted project-local configs cannot downgrade a user- or CLI-mandated stricter policy.**

---

## Policy Matrix

| Capability / Check | `Default` | `Trusted` | `Strict` | `Custom` (`wolfrs-policy.toml`) |
| :--- | :--- | :--- | :--- | :--- |
| **SHA-256 + `cap-std` Tar Guard** | Mandatory | Mandatory | Mandatory | Mandatory (non-disableable) |
| **Lockfile Pinning (`--locked`)** | Recommended (`CI` enforces) | **Required** | **Required** + checksums mandatory | Configurable |
| **Git Dependencies** | Allowed | Allowed if pinned (`rev` or locked SHA) | **Only pinned commit `rev`** (or blocked) | Configurable |
| **RustSec Advisories** | Warn on `add`/`build`; fail on `audit` | **Fail** on `Critical`/`High` (unless ignored w/ expiry) | **Fail** on *any* advisory or yanked crate | Configurable severity/ignore rules |
| **SPDX Licenses** | Warn on missing/unknown on `audit` | Optional allowlist | Enforced allowlist | Full `cargo-deny`-style SPDX rules |
| **`build.rs` & `proc-macro`** | Allowed for locked deps; warns on `add` | Allowed **only** if in `[security.trusted]` allowlist or sandboxed | **Blocked** unless explicit capability grant | Per-crate capability grants |
| **OS Build Sandbox** | Optional (opt-in) | **Enabled** (RO store/ws, RW `OUT_DIR`, no net) | **Mandatory fail-closed** (no net, strict FS) | Per-crate (`allow_network`, `allow_exec`, `allow_env`) |

### Capability Declaration Example (`wolfrs-policy.toml`)
```toml
mode = "custom"
fail_closed = true

[licenses]
allow = ["MIT", "LicenseRef-FPSCL-1.0", "BSD-3-Clause", "ISC"]

[capabilities."openssl-sys"]
allow_build_script = true
allow_network = false
allow_exec = ["cc", "pkg-config"]
allow_env = ["OPENSSL_DIR", "TARGET", "HOST"]
```

---

## Dependencies

- [security-architecture.md](./security-architecture.md)
- [configuration.md](./configuration.md)

## Related Documents

- [sandboxing.md](./sandboxing.md)
- [supply-chain-security.md](./supply-chain-security.md)

## Open Questions

None.
