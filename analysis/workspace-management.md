# WOLFRS Workspace Management Specification

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Cargo workspace discovery, virtual manifests, member globs, `[workspace.*]` inheritance, and unified lockfiles
> Last reviewed: 2026-12-04

## Purpose

Defines workspace handling inside `wolfrs-manifest` and `wolfrs-resolver` (`FEAT-WS-001`), ensuring seamless monorepo parity with Cargo.

## Scope

Covers `[workspace]` tables (`members`, `exclude`, `default-members`, `resolver`, `dependencies`, `package`, `lints`, `metadata.wolfrs`).

---

## Design

### 1. Workspace Discovery & Validation
- Walks upward from `--manifest-path` (or CWD) looking for the nearest root `Cargo.toml` containing `[workspace]` (unless member is listed in `workspace.exclude`).
- Expands `members` globs deterministically; rejects symlinked member directories escaping the workspace root under `Strict` trust policy.
- Supports **virtual manifests** (workspace root `Cargo.toml` without `[package]`).

### 2. Inheritance & Unified Resolution
- Resolves `dep = { workspace = true }` and `version.workspace = true` / `edition.workspace = true` / `rust-version.workspace = true` / `[lints] workspace = true` prior to dependency graph construction.
- Generates a single root `Cargo.lock` covering all workspace members simultaneously so member versions and shared transitive dependencies remain unified.
- `wolfrs add` / `remove` automatically respects `--package <member>` or workspace root conventions; `wolfrs build --workspace` / `-p <spec>` mirrors Cargo member selection flags.

---

## Dependencies

- [manifest-specification.md](./manifest-specification.md)
- [lockfile-specification.md](./lockfile-specification.md)

## Related Documents

- [resolver-design.md](./resolver-design.md)
- [compatibility-matrix.md](./compatibility-matrix.md)

## Open Questions

None.
