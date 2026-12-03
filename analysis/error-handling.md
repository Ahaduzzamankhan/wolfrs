# WOLFRS Error Handling Specification

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Typed subsystem errors (`thiserror`), unified `WolfError`, deterministic exit codes, and secret redaction
> Last reviewed: 2026-12-04

## Purpose

Defines the error taxonomy across all 12 crates so failures preserve structured context, never rely on `unwrap()`/`panic!()`, redact credentials, and map deterministically to CLI exit codes.

## Scope

Applies to every library crate (`wolfrs-*`) and `wolfrs-cli` exit handling ([rules.md](./rules.md) Section A & [agents.md](./agents.md) §5.3).

---

## Design

### 1. Layered Error Translation
1. Each library crate defines a `#[derive(Debug, thiserror::Error)]` enum (`ManifestError`, `RegistryError`, `ResolveError`, `DownloadError`, `StoreError`, `SecurityError`, `BuildError`, `CacheError`).
2. At crate boundaries (or CLI dispatch), errors convert into `wolfrs_core::WolfError`:
   - `code: ErrorCode` (e.g., `WOLF-CFG-001`, `WOLF-RES-002`, `WOLF-DL-003`, `WOLF-SEC-001`, `WOLF-BLD-004`).
   - `exit_code: ExitCode` (`0..6`).
   - `message: String` (pre-scrubbed of any secret tokens).
   - `remediation: Option<String>` (actionable next step).
   - `source: Option<Box<dyn Error + Send + Sync>>`.

### 2. Exit Code Mapping

| Exit Code | Category | Typical Causes |
| :--- | :--- | :--- |
| `0` | Success | Command completed cleanly |
| `1` | General / Operational | Test assertion failed, `fmt --check` diff, `clippy -D warnings`, `doctor` unhealthy |
| `2` | CLI / Config / Manifest | Unknown flag, malformed `Cargo.toml` or `.wolfrs/config.toml` |
| `3` | Resolution | PubGrub conflict, missing crate/version, MSRV mismatch, `links` conflict |
| `4` | Network / Registry | DNS/TLS failure, HTTP 404/429/5xx, `--offline` missing index/crate |
| `5` | Integrity / Security | SHA-256/BLAKE3 mismatch, tar path/symlink rejection, `TrustPolicy` block, `audit` fail |
| `6` | Build / Link | `rustc` error, `build.rs` failure, linker error |

---

## Dependencies

- `thiserror`
- [cli-specification.md](./cli-specification.md)

## Related Documents

- [diagnostics.md](./diagnostics.md)
- [rules.md](./rules.md)

## Open Questions

None.
