# WOLFRS Manifest Specification (`Cargo.toml` & Extensions)

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: `Cargo.toml` parsing, lossless `toml_edit` mutation, workspace inheritance, and optional WOLFRS metadata
> Last reviewed: 2026-12-04

## Purpose

Defines how `wolfrs-manifest` parses, validates, and mutates `Cargo.toml` files while remaining 100% compatible with Cargo and `rust-analyzer`.

## Scope

Covers package manifests, dependency tables, feature declarations, profiles, targets, and `[package.metadata.wolfrs]` extensions. Workspace-level rules are detailed in [workspace-management.md](./workspace-management.md).

---

## Design

### 1. Cargo Manifest Parity (`[VERIFIED FACT]` Cargo Baseline)
- Supports all standard Cargo sections: `[package]`, `[lib]`, `[[bin]]`, `[[example]]`, `[[test]]`, `[[bench]]`, `[dependencies]`, `[dev-dependencies]`, `[build-dependencies]`, `[target.<cfg>.dependencies]`, `[features]`, `[profile.*]`, `[workspace]`, `[patch.*]`, `[replace]`, and `[lints]`.
- Enforces `resolver = "1" | "2" | "3"` rules (defaulting Edition 2021 to `"2"` and Edition 2024 to `"3"` MSRV-aware, matching Cargo).
- Uses `toml_edit` for `wolfrs add` and `wolfrs remove` so comments, ordering, and formatting are preserved.

### 2. WOLFRS Extensions Without Breaking Cargo
- **Rule:** WOLFRS **never** introduces custom top-level `Cargo.toml` keys that `cargo` would reject with unused-key warnings or errors.
- Project-specific WOLFRS preferences (such as `trust_policy`, trusted `build.rs` allowlists, `WolfPilot` defaults, or linker settings) live in either:
  1. `.wolfrs/config.toml` (preferred, see [configuration.md](./configuration.md)), or
  2. `[package.metadata.wolfrs]` / `[workspace.metadata.wolfrs]` inside `Cargo.toml` (valid Cargo metadata tables ignored by `cargo`).

### 3. Validation & Safety Limits
- Maximum manifest file size: `10 MiB` (prevents parser memory DoS).
- Validates feature syntax (`dep:pkg`, `pkg?/feat`, no self-cycles) at parse time (`FEAT-MAN-002`).
- Enforces `crates.io` crate naming rules on `init`/`new`/`package`/`publish`.

---

## Dependencies

- `toml_edit`, `semver`, `serde`
- [configuration.md](./configuration.md)

## Related Documents

- [workspace-management.md](./workspace-management.md)
- [lockfile-specification.md](./lockfile-specification.md)
- [resolver-design.md](./resolver-design.md)

## Open Questions

None.
