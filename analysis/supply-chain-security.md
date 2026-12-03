# WOLFRS Supply-Chain Security (`wolfrs audit` & Provenance)

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: RustSec advisory database integration, SPDX license compliance, yanked-crate detection, and future provenance hooks
> Last reviewed: 2026-12-04

## Purpose

Specifies `wolfrs audit` (`FEAT-SEC-003`) and supply-chain provenance verification (`FEAT-SEC-004`), consolidating core `cargo-audit` and `cargo-deny` workflows natively inside `wolfrs-security`.

## Scope

Covers advisory syncing/offline querying, license/source policy evaluation, and extensible OIDC/Sigstore provenance hooks.

---

## Design

### 1. RustSec & License Auditing (`wolfrs audit`)
- **Advisory Database:** Syncs `rustsec/advisory-db` into `~/.wolfrs/advisories/rustsec/` via `gix` / conditional HTTP; supports `--no-fetch` and `--offline` in air-gapped CI (failing closed in `--ci` if no local DB exists).
- **Checks Executed:**
  1. Vulnerabilities (`RUSTSEC-*` CVEs) and unsoundness advisories against `Cargo.lock`.
  2. Unmaintained / yanked crate versions against local/cached sparse registry index.
  3. SPDX license expression evaluation (`spdx` crate) against `allow` / `deny` policy rules.
  4. Registry source allowlists & unpinned Git dependency checks.
  5. Summary of third-party crates introducing `build.rs` or `proc-macro = true`.
- **Actionable Remediation (`--fix`):** Proposes minimal safe lockfile version bumps resolving flagged advisories without breaking SemVer compatibility.

### 2. Provenance & Trusted Publishing Hooks (`FEAT-SEC-004`, P3 Future)
- Defines a `ProvenanceVerifier` trait in `wolfrs-security` ready to validate `crates.io` Trusted Publishing (RFC 3691 OIDC) / Sigstore attestation bundles once standardized registry endpoints expose them.
- `wolfrs publish` supports short-lived OIDC tokens emitted by CI credential providers without storing long-lived API secrets on disk.

---

## Dependencies

- `rustsec`, `spdx`, `gix`
- [trust-policy.md](./trust-policy.md)
- [lockfile-specification.md](./lockfile-specification.md)

## Related Documents

- [research.md](./research.md) §17.4
- [threat-model.md](./threat-model.md) (`T3`, `T4`, `T6`)

## Open Questions

None.
