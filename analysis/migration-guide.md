# WOLFRS Migration Guide (From Cargo)

> Status: Proposed (Guide for Future MVP/v1.0 Users)
> Scope: Moving existing Rust projects from `cargo` (and `cargo-audit`/`cargo-nextest`/`sccache`) to `wolfrs`
> Last reviewed: 2026-12-04

## Purpose

Helps Rust teams adopt `wolfrs` cleanly on existing repositories without breaking `Cargo.toml`, `Cargo.lock`, `.cargo/config.toml`, or `cargo`-using contributors.

## Scope

Covers zero-change drop-in usage, command mapping, `install` semantics, trust policy adoption, and fallback to `cargo`.

---

## Migration Steps

### 1. Drop-In Compatibility (Zero Repository Edits Required)
Existing projects with `Cargo.toml`, `Cargo.lock`, and `.cargo/config.toml` work directly with `wolfrs`:
- `cargo build` -> `wolfrs build`
- `cargo check` -> `wolfrs check`
- `cargo test` -> `wolfrs test` (add `--runner nextest` if `cargo-nextest` is used)
- `cargo add <dep>` -> `wolfrs add <dep>`
- `cargo fmt` / `cargo clippy` / `cargo doc` -> `wolfrs fmt` / `wolfrs clippy` / `wolfrs doc`
- `cargo audit` / `cargo deny check` -> `wolfrs audit`

### 2. Important Behavioral Differences to Note
1. **`wolfrs install` (no arguments):** Hydrates workspace dependencies into `wolfrs-store` without compiling (Bun-style). To install a local binary executable like `cargo install --path .`, pass `--path .` explicitly.
2. **Security Policy (`Default` -> `Trusted` / `Strict`):** Under `Trusted` or `Strict`, crates with `build.rs` or `proc-macro`s require allowlisting in `.wolfrs/config.toml` (`[security.trusted]`) or OS sandboxing ([trust-policy.md](./trust-policy.md)).
3. **Mixing `cargo` and `wolfrs` in the Same Team:** Safe! `wolfrs` generates standard `Cargo.lock` v3/v4 files (`TD-006`).

---

## Dependencies

- [command-reference.md](./command-reference.md)
- [compatibility-matrix.md](./compatibility-matrix.md)

## Related Documents

- [configuration.md](./configuration.md)
- [troubleshooting.md](./troubleshooting.md)

## Open Questions

None.
