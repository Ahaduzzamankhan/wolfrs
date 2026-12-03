# WOLFRS Troubleshooting Guide

> Status: Proposed (Operational Playbook for Future Releases)
> Scope: Diagnosing and resolving common resolution, TLS, filesystem, sandbox, and build failures
> Last reviewed: 2026-12-04

## Purpose

Provides deterministic diagnostic steps using `wolfrs doctor`, `wolfrs cache`, and `wolfrs analyze` for common failure modes.

## Scope

Covers network/TLS proxies, lockfile mismatches, Windows/Linux/macOS filesystem issues, sandbox blocks, and OOM builds.

---

## Common Issues & Resolutions

1. **First Diagnostic Step:** Run `wolfrs doctor` to inspect toolchain paths, linkers, TLS root verification, filesystem linking support, and sandbox availability.
2. **Corporate Proxy / Custom TLS Root CA Fails (`Exit Code 4`):** Ensure OS trust store contains the corporate root CA (`rustls-platform-verifier`) or check proxy env vars (`HTTPS_PROXY`). Never disable TLS verification.
3. **Offline Mode Missing Artifact (`Exit Code 4`):** Run `wolfrs install --project` while online first; verify with `wolfrs cache info`.
4. **`Strict` / `Trusted` Policy Blocks `build.rs` or `proc-macro` (`Exit Code 5`):** Inspect the flagged crate (`wolfrs info <crate>`), verify its build script safety, and either add it to `[security.trusted]` in `.wolfrs/config.toml` or declare scoped capabilities in `wolfrs-policy.toml` ([trust-policy.md](./trust-policy.md)).
5. **Landlock / Sandbox Unavailable on Older Linux (`Exit Code 5`):** `wolfrs doctor` reports Linux kernel `< 5.13`. Upgrade kernel or switch from `Strict` fail-closed mode only after reviewing risk.
6. **Build Runs Out of Memory (`Exit Code 6`):** Switch to `wolfrs build --profile-resource low-resource` (`WolfPilot`) and inspect bottlenecks with `wolfrs analyze --memory`.
7. **Corrupted Local Store or Cache (`Exit Code 5`):** Run `wolfrs cache verify` followed by `wolfrs cache gc` to purge corrupted entries and re-fetch cleanly.

---

## Dependencies

- [diagnostics.md](./diagnostics.md)
- [error-handling.md](./error-handling.md)

## Related Documents

- [trust-policy.md](./trust-policy.md)
- [cross-platform-support.md](./cross-platform-support.md)

## Open Questions

None.
