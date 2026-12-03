# WOLFRS Plugin System Design

> Status: Draft (Post-MVP / Future Scoping — No Speculative Runtime in MVP)
> Scope: Scoped external subcommands (`wolfrs-<name>`) and security-gated plugin discovery
> Last reviewed: 2026-12-04

## Purpose

Defines a clean, security-conscious design for external `wolfrs-<name>` subcommands and policy plugins, deferred past MVP so core subsystems stabilize without premature plugin API lock-in ([rules.md](./rules.md) Rule C & E).

## Scope

Covers CLI subcommand discovery (`wolfrs-<cmd>`), metadata handshakes, and trust policy gating.

---

## Design

### 1. Explicit Non-Goals for MVP / Beta
- WOLFRS will **not** embed a dynamic ABI plugin loader (`.so`/`.dll`) or heavy JS/Lua scripting VM in `v0.1`–`v1.0`. Rust has no stable dynamic ABI, and native built-in commands (`audit`, `fmt`, `clippy`, `doctor`, `analyze`) eliminate the primary need for fragmented plugins.

### 2. Scoped External Subcommand Dispatch (Post-v1.0)
- **Discovery:** Searches trusted configured plugin directories (never `.` in CWD) for `wolfrs-<name>` executables.
- **Trust Gate:** Under `Strict` / `Trusted` policies, external plugins require explicit registration in `.wolfrs/config.toml` (`[plugins.allowed]`) with optional SHA-256 pinning—preventing `PATH` hijacking.
- **IPC Contract:** Passes `--manifest-path`, `WOLFRS_HOME`, and resolved `wolfrs metadata --format-version 1` JSON via environment/stdin; never forwards raw registry tokens.

---

## Dependencies

- [extensibility.md](./extensibility.md)
- [trust-policy.md](./trust-policy.md)

## Related Documents

- [cli-specification.md](./cli-specification.md)
- [threat-model.md](./threat-model.md) (`T8`)

## Open Questions

None; intentionally deferred until post-v1.0 demand is validated.
