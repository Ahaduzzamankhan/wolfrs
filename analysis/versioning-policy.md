# WOLFRS Versioning Policy

> Status: Proposed (Design Baseline)
> Scope: SemVer 2.0 policy for the `wolfrs` CLI, internal crates, JSON schemas, and on-disk store/cache formats
> Last reviewed: 2026-12-04

## Purpose

Defines backward-compatibility guarantees across WOLFRS releases, JSON schemas, and `~/.wolfrs/` disk formats.

## Scope

Covers CLI flags, `--message-format=json`, `wolfrs.toml` schema, `store/v1/` & `cache/v1/` layouts, and workspace crates.

---

## Versioning Rules

1. **CLI & Product SemVer (`wolfrs`):**
   - `0.1.x-alpha` (MVP), `0.5.x-beta` (Beta), `1.0.0+` (Stable).
   - Post-`1.0.0`, breaking CLI flag removals, exit code changes, or `.wolfrs/config.toml` breaking schema changes require a **MAJOR** bump and a documented deprecation cycle.
2. **Store & Cache Layout Versioning (`store/v1/`, `cache/v1/`):**
   - Versioned by explicit directory suffix (`v1`, `v2`). Incompatible store changes bump the format version cleanly and provide automatic cleanup/migration without corrupting older runs.
3. **JSON Event Stream (`schema_version: 1`):**
   - Additive fields are minor/non-breaking; breaking schema shifts increment `schema_version`.
   - `wolfrs metadata --format-version 1` stays strictly locked to Cargo's schema.
4. **MSRV Policy:**
   - WOLFRS self-build MSRV is `1.89.0+` (`TD-005`). Bumping MSRV is treated as a minor/explicitly documented change in release notes.

---

## Dependencies

- [release-engineering.md](./release-engineering.md)
- [api-specification.md](./api-specification.md)

## Related Documents

- [compatibility-matrix.md](./compatibility-matrix.md)
- [migration-guide.md](./migration-guide.md)

## Open Questions

None.
