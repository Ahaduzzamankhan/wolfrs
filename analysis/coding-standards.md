# WOLFRS Rust Coding Standards

> Status: Accepted (Engineering Baseline)
> Scope: Concrete Rust style, workspace lint configuration, idiomatic patterns, and safety annotation rules
> Last reviewed: 2026-12-04

## Purpose

Translates the mandatory rules in [rules.md](./rules.md) into concrete Rust conventions and workspace `[workspace.lints]` settings.

## Scope

Covers all Rust source files under `crates/`, `tests/`, and `benches/`.

---

## Workspace Lints & Style Conventions

### 1. Mandatory `[workspace.lints]` Configuration
```toml
[workspace.lints.rust]
unsafe_code = "deny"
rust_2018_idioms = { level = "warn", priority = -1 }

[workspace.lints.clippy]
unwrap_used = "deny"
expect_used = "deny"
panic = "deny"
todo = "deny"
unimplemented = "deny"
dbg_macro = "deny"
```
*(Tests inside `#[cfg(test)]` or integration tests may use `.unwrap()`/`.expect()` where appropriate for test assertions; production library code must propagate typed errors.)*

### 2. Idiomatic Patterns
- **Strong Types:** Wrap digests (`Sha256Digest`, `Blake3Digest`), crate names (`CrateName`), and paths instead of passing raw `String`s.
- **Formatting:** Standard `rustfmt.toml` defaults (`cargo fmt --all`).
- **Safety Comments:** Any strictly isolated module overriding `unsafe_code` requires `// SAFETY:` on every `unsafe` block detailing invariants, aliasing, lifetime bounds, and OS error handling.
- **Docstrings:** Every `pub` item must have a concise `///` doc comment; avoid noise comments on self-evident private lines.

---

## Dependencies

- [rules.md](./rules.md) Sections A–E

## Related Documents

- [error-handling.md](./error-handling.md)
- [dependency-policy.md](./dependency-policy.md)

## Open Questions

None.
