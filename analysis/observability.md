# WOLFRS Observability & Privacy Specification

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Structured `tracing` logging, zero-egress local telemetry (`crate_profiles.sqlite`), and secret scrubbing
> Last reviewed: 2026-12-04

## Purpose

Defines WOLFRS's structured internal observability (`tracing`) and privacy-preserving local performance telemetry (`FEAT-TEL-001`) powering `WolfPilot` and `wolfrs analyze`.

## Scope

Covers runtime logs, local SQLite telemetry, `--message-format=json` events, and mandatory secret redaction.

---

## Design

### 1. Zero-Upload Privacy Guarantee
- **Zero Phone-Home:** WOLFRS **never** sends analytics, crash dumps, dependency lists, or build telemetry to any external server.
- **Local-Only Telemetry:** Build unit durations, peak child RSS (`sysinfo`), and cache hit/miss counters are stored strictly on-disk under `~/.wolfrs/telemetry/crate_profiles.sqlite` (capped by size retention; disabled via `--no-telemetry` or `telemetry.local = false`).
- **Ephemeral CI Resilience:** If `$WOLFRS_HOME` is read-only or unavailable, telemetry recording degrades silently without failing the build.

### 2. Structured `tracing` & Secret Redaction
- Uses `tracing` spans (`resolve`, `download`, `extract`, `policy_eval`, `compile_unit`) controlled by `-v`/`-q` and `WOLFRS_LOG`.
- Custom `SecretRedactingLayer` masks bearer tokens, `CARGO_REGISTRY_TOKEN`, `WOLFRS_TOKEN`, and URL userinfo (`https://user:pass@...`) before any log, JSON event, or exported diagnostic bundle is emitted.

---

## Dependencies

- `tracing`, `tracing-subscriber`, `rusqlite`
- [diagnostics.md](./diagnostics.md)

## Related Documents

- [wolfpilot-design.md](./wolfpilot-design.md)
- [security-architecture.md](./security-architecture.md)

## Open Questions

None.
