# WOLFRS Diagnostics Specification (`wolfrs-diagnostics`)

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Terminal and JSON diagnostic rendering, PubGrub conflict trees, `wolfrs doctor`, and `wolfrs analyze`
> Last reviewed: 2026-12-04

## Purpose

Defines `wolfrs-diagnostics`, decoupling business logic from presentation while delivering clear human error reports, environment health checks (`doctor`), and build bottleneck analysis (`analyze`).

## Scope

Covers TTY/non-TTY rendering, `--message-format=json`, PubGrub explanation trees, `wolfrs doctor`, and `wolfrs analyze`.

---

## Design

### 1. Rendering Modes
- **Human TTY Mode:** Colored spans, progress bars, concise remediation hints; disables ANSI codes automatically when stdout/stderr is piped or `NO_COLOR` / `--color=never` is set.
- **JSON Mode (`--message-format=json`):** Structured NDJSON lines on stdout (`schema_version: 1`) forwarding `rustc` JSON diagnostics verbatim and emitting resolution/download/audit events cleanly.

### 2. Built-In Diagnostic Commands
1. **`wolfrs doctor` (`FEAT-DIAG-001`):** Probes `rustc`/`cargo`/`rustfmt`/`clippy` presence & versions, default/optional linkers (`rust-lld`, `mold`, `wild`), TLS trust store (`rustls-platform-verifier`), filesystem CoW/hardlink capability on `$WOLFRS_HOME` vs. CWD, OS sandbox readiness (Landlock ABI / Seatbelt / AppContainer), and `store.sqlite`/`cache.sqlite` health.
2. **`wolfrs analyze` (`FEAT-DIAG-001`):** Reads local `crate_profiles.sqlite` telemetry to display critical-path compilation chains, `proc-macro` wait bottlenecks, peak RSS spikes per unit, linker share of build wall time, and `wolfrs-cache` hit/miss breakdown.
3. **PubGrub Conflict Trees:** Translates `pubgrub` derivation graphs into human-readable dependency chains explaining *which* crates forced incompatible version/MSRV constraints.

---

## Dependencies

- `serde_json`, `tracing`
- [error-handling.md](./error-handling.md)
- [observability.md](./observability.md)

## Related Documents

- [resolver-design.md](./resolver-design.md)
- [wolfpilot-design.md](./wolfpilot-design.md)

## Open Questions

None.
