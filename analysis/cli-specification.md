# WOLFRS CLI Specification

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: CLI grammar, global flags, output streams, exit codes, and Cargo CLI parity rules
> Last reviewed: 2026-12-04

## Purpose

Defines the structural contract for the `wolfrs` executable (`wolfrs-cli`) so all 30 subcommands share uniform flag parsing, stream separation, exit codes, and interactive/CI behavior.

## Scope

Covers global CLI architecture, argument parsing, TTY vs. CI behavior, and stream contracts. Per-command syntax and flags are indexed in [command-reference.md](./command-reference.md) and fully specified in [feature.md](./feature.md) Part I.

---

## Design

### 1. Command Invocation & Aliasing
- Primary executable: `wolfrs`.
- Optional short alias `wolf`: created **only** via `wolfrs self install-alias` (`TD-008`).
- Startup target: `--help` and `--version` must avoid config/network/SQLite initialization.

### 2. Global Flags

| Flag | Values / Default | Behavior |
| :--- | :--- | :--- |
| `-h, --help` | — | Print concise help and exit `0` |
| `-V, --version` | — | Print `wolfrs <semver> (<hash> <date> <triple>)` |
| `-v, --verbose` / `-q, --quiet` | Counter / Bool | Adjust `wolfrs-diagnostics` verbosity |
| `--color` | `auto` (default), `always`, `never` | Honor `NO_COLOR` and TTY detection |
| `--message-format` | `human` (default), `json` | Switch stdout/stderr to NDJSON event stream |
| `--manifest-path` | `<PATH>` | Explicit `Cargo.toml` path |
| `--locked` / `--frozen` / `--offline` | Bool | Lockfile immutability & zero-network guarantees |
| `--config` | `<KEY=VALUE>` | Highest-precedence inline config override |
| `--profile-resource` | `fast`, `balanced`, `low-resource` | Override `WolfPilot` scheduling profile |
| `--trust-policy` | `default`, `trusted`, `strict`, `custom` | Override `wolfrs-security` trust policy |

### 3. Stream & Exit Code Contract
- **Stdout:** Primary command output (`metadata` JSON, `tree`, `search`, `config get`, `--message-format=json` events, or child stdout on `run`).
- **Stderr:** Progress bars, warnings, errors, `rustc` diagnostics, and `WolfPilot` status notices.
- **Non-TTY / CI Mode:** Disables interactive prompts (`--ci` or `CI=true`); fails fast if user approval would be required.
- **Exit Codes:** `0` Success, `1` General/Test/Lint/Audit failure, `2` CLI/Config error, `3` Resolution failure, `4` Network/Registry failure, `5` Integrity/Security violation, `6` Compilation/Linker/`build.rs` failure. (`wolfrs run` propagates child exit code upon execution.)

---

## Dependencies

- [feature.md](./feature.md) Part I
- [error-handling.md](./error-handling.md)
- [configuration.md](./configuration.md)

## Related Documents

- [command-reference.md](./command-reference.md) — Subcommand quick reference & Cargo mapping
- [diagnostics.md](./diagnostics.md) — Terminal & JSON diagnostic rendering

## Open Questions

None.
