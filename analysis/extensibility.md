# WOLFRS Extensibility Architecture

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Stable trait extension points and Cargo subcommand interoperability without bloated plugin runtimes
> Last reviewed: 2026-12-04

## Purpose

Documents how WOLFRS supports customization (registries, credential providers, linkers, test runners, and external subcommands) cleanly without introducing speculative abstractions ([rules.md](./rules.md) Section E).

## Scope

Covers trait-based internal extension points, Cargo credential provider protocol, and external tool integration (`cargo-nextest`, `sccache`).

---

## Design

### 1. Internal Trait Extension Points
1. **`RegistryBackend` (`wolfrs-registry`):** Sparse HTTP, Git (`gix`), local vendor, and offline cache backends.
2. **`MaterializeBackend` (`wolfrs-store`):** `clonefile`, `hardlink`, `copy` implementations.
3. **`SandboxBackend` (`wolfrs-security`):** Landlock/`seccomp`, Seatbelt, AppContainer.
4. **`ProvenanceVerifier` (`wolfrs-security`, P3):** Pluggable OIDC/Sigstore verification hook.

### 2. External Ecosystem Interoperability
- **Credential Providers:** Supports Cargo's external credential provider binary protocol (`cargo:token`, OS keychain helpers).
- **Test Runners & Wrappers:** `--runner nextest` delegates test execution to `cargo-nextest`; Stage 2 supports existing `RUSTC_WRAPPER=sccache` configurations cleanly.
- **Subcommand Fallback:** Unknown `wolfrs <subcommand>` invocations do **not** silently execute arbitrary `cargo-*` binaries on `PATH` under `Strict` trust policy; explicit extension hooks are governed by [plugin-system.md](./plugin-system.md).

---

## Dependencies

- [crate-design.md](./crate-design.md)
- [plugin-system.md](./plugin-system.md)

## Related Documents

- [registry-specification.md](./registry-specification.md)
- [trust-policy.md](./trust-policy.md)

## Open Questions

None.
