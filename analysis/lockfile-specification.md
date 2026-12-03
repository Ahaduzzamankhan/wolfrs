# WOLFRS Lockfile Specification (`Cargo.lock`)

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: `Cargo.lock` v3/v4 parsing, deterministic serialization, URL normalization, and tamper verification
> Last reviewed: 2026-12-04

## Purpose

Defines `wolfrs-manifest`'s lockfile contract guaranteeing byte-for-byte deterministic `Cargo.lock` compatibility with Cargo.

## Scope

Covers `Cargo.lock` versions `3` and `4` (`[VERIFIED FACT]` v4 stabilized in Rust 1.78 / standard in 1.83+), read-only compatibility for v1/v2, and security validation rules.

---

## Design

### 1. Format & Compatibility Contract (`TD-006`)
- **No Proprietary Binary Lockfile:** WOLFRS reads and writes standard Cargo TOML `Cargo.lock` (`version = 3` or `version = 4`).
- **Preserving Lockfile Version:** Existing `version = 3` lockfiles remain `version = 3` unless upgraded or configured; new lockfiles default to `version = 4` (matching modern Cargo).
- **Source URL Normalization:**
  - `crates.io` sparse index (`sparse+https://index.crates.io/`) is serialized in `Cargo.lock` as `source = "registry+https://github.com/rust-lang/crates.io-index"` for seamless Cargo parity.
  - Git dependencies use Cargo v3/v4 query parameters + commit fragment: `git+<url>?branch=<name>#<sha1>` (or `?tag=...`, `?rev=...`).
- **Deterministic Ordering:** Packages sorted lexicographically by `(name, version, source)`; dependencies within each `[[package]]` sorted lexicographically.

### 2. Security & Integrity Rules
- `--locked` / `--frozen` / `--ci` modes abort with exit code `3` or `5` if `Cargo.lock` is missing, out-of-sync with `Cargo.toml`, or contains tampered `checksum` fields.
- Whenever a registry index entry is available (cached or fetched), `wolfrs` cross-checks `Cargo.lock`'s `checksum` (SHA-256) against the registry index `cksum`; any mismatch triggers `IntegrityError` (exit code `5`) before extraction or build.
- `[metadata]` SHA-256 checksums in `Cargo.lock` must never be stripped or forged.

---

## Dependencies

- [manifest-specification.md](./manifest-specification.md)
- [registry-specification.md](./registry-specification.md)

## Related Documents

- [technical-decisions.md](./technical-decisions.md) (`TD-006`)
- [security-architecture.md](./security-architecture.md)

## Open Questions

None.
