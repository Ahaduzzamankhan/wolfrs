# WOLFRS Release Engineering

> Status: Proposed (Design Baseline — No Releases Yet)
> Scope: Reproducible multi-target builds, cryptographic signing, SHA-256 manifests, and `wolfrs self update`
> Last reviewed: 2026-12-04

## Purpose

Specifies how WOLFRS builds, signs, verifies, and distributes official binaries for all 5 target triples cleanly and reproducibly.

## Scope

Covers release artifacts, signing, verification metadata, and `wolfrs self update` (`FEAT-SELF-001`).

---

## Design

### 1. Release Artifacts (5 Primary Targets)
- `wolfrs-<ver>-x86_64-unknown-linux-gnu.tar.xz` (plus optional musl static build evaluation)
- `wolfrs-<ver>-aarch64-unknown-linux-gnu.tar.xz`
- `wolfrs-<ver>-x86_64-pc-windows-msvc.zip`
- `wolfrs-<ver>-aarch64-apple-darwin.tar.xz`
- `wolfrs-<ver>-x86_64-apple-darwin.tar.xz`

### 2. Reproducibility & Signing
- Build with pinned `rust-toolchain.toml`, `--locked`, `SOURCE_DATE_EPOCH`, and `--remap-path-prefix` so release artifacts are deterministic.
- Generate `SHA256SUMS` and cryptographic signatures (Minisign / Sigstore Cosign bundle) from protected release CI workflows using OIDC—never developer laptops.

### 3. `wolfrs self update` Safety
- Downloads release manifest + signature, verifies SHA-256 + embedded public signing key, and rejects unsigned downgrades.
- Detects package-manager-managed installs (Homebrew, Scoop, Cargo) and advises the user instead of mutating managed directories.
- On Windows, stages the new binary, renames the running `.exe` to `.old`, moves the new binary into place, and cleans `.old` on next startup.

---

## Dependencies

- [ci-cd.md](./ci-cd.md)
- [versioning-policy.md](./versioning-policy.md)

## Related Documents

- [security-architecture.md](./security-architecture.md)
- [roadmap.md](./roadmap.md) (Phase 14)

## Open Questions

None.
