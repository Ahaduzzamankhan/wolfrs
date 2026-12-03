# WOLFRS Command Reference

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Quick-reference index of all 30 `wolfrs` commands, Cargo parity status, and owning crates
> Last reviewed: 2026-12-04

## Purpose

Provides an engineer-ready command matrix mapping every `wolfrs` command to its Cargo counterpart, origin status, target milestone, and authoritative specification in [feature.md](./feature.md) Part I.

## Scope

Covers all 30 planned commands. Detailed syntax, flags, and error behavior live in [feature.md](./feature.md) §1–30 (authoritative source).

---

## Command Matrix (All Commands Currently Planned — Not Implemented)

| Command | Cargo Equivalent | Category | Milestone | Primary Crates |
| :--- | :--- | :--- | :--- | :--- |
| `wolfrs init` | `cargo init` | Project | MVP (Phase 2) | `wolfrs-cli`, `wolfrs-manifest` |
| `wolfrs new` | `cargo new` | Project | MVP (Phase 2) | `wolfrs-cli`, `wolfrs-manifest` |
| `wolfrs add` | `cargo add` (+ security check) | Dependencies | MVP (Phase 7) | `wolfrs-manifest`, `wolfrs-resolver`, `wolfrs-security` |
| `wolfrs remove` | `cargo remove` | Dependencies | MVP (Phase 7) | `wolfrs-manifest`, `wolfrs-resolver` |
| `wolfrs install` | `cargo install` / Bun-style `--project` | Install / Store | MVP (Phase 7) / Beta (Phase 12) | `wolfrs-store`, `wolfrs-download`, `wolfrs-build` |
| `wolfrs uninstall` | `cargo uninstall` | Install / Store | Beta (Phase 12) | `wolfrs-store`, `wolfrs-manifest` |
| `wolfrs update` | `cargo update` | Dependencies | MVP (Phase 7) | `wolfrs-manifest`, `wolfrs-resolver`, `wolfrs-registry` |
| `wolfrs build` | `cargo build` (+ `WolfPilot`) | Build | MVP (Phase 8) | `wolfrs-build`, `wolfrs-cache`, `wolfrs-security` |
| `wolfrs check` | `cargo check` (+ trust gate) | Build | MVP (Phase 8) | `wolfrs-build`, `wolfrs-security` |
| `wolfrs run` | `cargo run` | Build | MVP (Phase 8) | `wolfrs-build` |
| `wolfrs test` | `cargo test` / `cargo-nextest` | Testing | MVP (Phase 8) / Beta (Phase 12) | `wolfrs-build`, `wolfrs-diagnostics` |
| `wolfrs bench` | `cargo bench` | Testing | MVP (Phase 8) | `wolfrs-build` |
| `wolfrs clean` | `cargo clean` | Maintenance | MVP (Phase 8) | `wolfrs-build`, `wolfrs-cache` |
| `wolfrs fix` | `cargo fix` | Tooling | MVP (Phase 8) | `wolfrs-build` |
| `wolfrs fmt` | `cargo fmt` | Tooling | Beta (Phase 12) | `wolfrs-build`, `wolfrs-manifest` |
| `wolfrs clippy` | `cargo clippy` | Tooling | Beta (Phase 12) | `wolfrs-build`, `wolfrs-diagnostics` |
| `wolfrs doc` | `cargo doc` | Tooling | Beta (Phase 12) | `wolfrs-build` |
| `wolfrs tree` | `cargo tree` (+ security badges) | Inspection | MVP (Phase 4) | `wolfrs-resolver`, `wolfrs-diagnostics` |
| `wolfrs search` | `cargo search` | Registry | MVP (Phase 3) | `wolfrs-registry` |
| `wolfrs info` | `cargo info` (+ advisory status) | Registry | MVP (Phase 3) | `wolfrs-registry`, `wolfrs-security` |
| `wolfrs publish` | `cargo publish` | Registry | v1.0 (Phase 13) | `wolfrs-registry`, `wolfrs-build`, `wolfrs-security` |
| `wolfrs package` | `cargo package` | Registry | MVP (Phase 8) | `wolfrs-manifest`, `wolfrs-store`, `wolfrs-build` |
| `wolfrs audit` | `cargo-audit` + `cargo-deny` | Security | Beta (Phase 11) | `wolfrs-security`, `wolfrs-diagnostics` |
| `wolfrs metadata` | `cargo metadata` | Inspection | MVP (Phase 4) | `wolfrs-manifest`, `wolfrs-resolver` |
| `wolfrs config` | `cargo config` (stabilized) | Config | MVP (Phase 2) | `wolfrs-config` |
| `wolfrs cache` | `cargo-cache` + store GC (`WOLFRS`) | Storage / Cache | Beta (Phase 10) | `wolfrs-store`, `wolfrs-cache` |
| `wolfrs analyze` | `cargo build --timings` superset (`WOLFRS`) | Diagnostics | Beta (Phase 12) | `wolfrs-build`, `wolfrs-diagnostics` |
| `wolfrs doctor` | *No Cargo built-in* (`WOLFRS`) | Diagnostics | Beta (Phase 12) | `wolfrs-diagnostics` |
| `wolfrs self update` | *Analogous to `rustup self update`* (`WOLFRS`) | Lifecycle | v1.0 (Phase 14) | `wolfrs-cli`, `wolfrs-download`, `wolfrs-security` |
| `wolfrs help` | `cargo help` | Help | MVP (Phase 1) | `wolfrs-cli` |

### Key UX Examples
```bash
# Hydrate workspace dependencies into CAS without compiling (Bun-style)
wolfrs install --project --locked

# Build with balanced WolfPilot resource control & Trusted security policy
wolfrs build --profile-resource balanced --trust-policy trusted

# Audit Cargo.lock against RustSec advisories, licenses, and untrusted build scripts
wolfrs audit --deny advisories --deny licenses
```

---

## Dependencies

- [cli-specification.md](./cli-specification.md)
- [feature.md](./feature.md) Part I (authoritative command specs)

## Related Documents

- [roadmap.md](./roadmap.md) — Delivery phase per command
- [compatibility-matrix.md](./compatibility-matrix.md) — Exact Cargo flag parity status

## Open Questions

None.
