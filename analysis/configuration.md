# WOLFRS Configuration Specification (`wolfrs-config`)

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Hierarchical Cargo-compatible configuration precedence, `.wolfrs/config.toml`, env mapping, and security guards
> Last reviewed: 2026-12-04

## Purpose

Specifies how `wolfrs-config` merges Cargo configurations (`.cargo/config.toml`, `CARGO_*`) with WOLFRS-specific settings (`.wolfrs/config.toml`, `WOLFRS_*`, CLI flags) cleanly and deterministically.

## Scope

Covers file discovery, environment variable mapping, array/scalar merge semantics, and `wolfrs config get|list|set`.

---

## Design

### 1. Configuration Precedence (Highest -> Lowest)
1. **CLI Flags:** `--config KEY=VALUE`, `--profile-resource`, `--trust-policy`, `--offline`, `--locked`.
2. **Environment Variables:** `WOLFRS_<SECTION>_<KEY>` and Cargo-compatible `CARGO_<SECTION>_<KEY>` (dots/dashes -> underscores, uppercase).
3. **Project Config:** Walking upward from CWD to workspace root: `.wolfrs/config.toml` -> `.cargo/config.toml`.
4. **User Global Config:** `$WOLFRS_HOME/config.toml` -> `$CARGO_HOME/config.toml`.
5. **Built-In Defaults:** `WolfPilot = balanced`, `TrustPolicy = default`, `linker = auto`, `registry = crates.io (sparse)`.

### 2. Security Precedence Guard
A repository-local `.wolfrs/config.toml` or `.cargo/config.toml` **must never** silently:
- Downgrade a user/CI-configured `Strict` or `Trusted` `TrustPolicy` to `Default`.
- Override custom TLS root CAs or disable checksum checks without explicit user/CLI authorization.

### 3. Representative `.wolfrs/config.toml` Schema
```toml
[build]
linker = "auto"            # auto | lld | mold | wild | system
resource-profile = "balanced" # fast | balanced | low-resource

[security]
trust-policy = "trusted"   # default | trusted | strict | custom
trusted = ["serde_derive", "tokio-macros"]

[telemetry]
local = true               # strictly local SQLite; zero network egress
```

---

## Dependencies

- `toml`, `serde`, `directories`
- [trust-policy.md](./trust-policy.md)

## Related Documents

- [manifest-specification.md](./manifest-specification.md)
- [compatibility-matrix.md](./compatibility-matrix.md)

## Open Questions

None.
