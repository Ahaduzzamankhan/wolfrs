# WOLFRS Compatibility Matrix

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Explicit Cargo feature/command parity map distinguishing existing Cargo behavior from planned WOLFRS target milestones
> Last reviewed: 2026-12-04

## Purpose

Maintains an honest, non-exaggerated record of Cargo ecosystem compatibility: what Cargo supports today (`[VERIFIED FACT]`), what WOLFRS targets at each milestone, and known deliberate divergences.

## Scope

Covers manifests, lockfiles, registries, resolver semantics, CLI commands, and build orchestration.

---

## Compatibility Matrix

| Capability | Cargo Baseline (`[VERIFIED FACT]`) | WOLFRS Target Milestone | Notes / Planned Divergence |
| :--- | :--- | :--- | :--- |
| **`Cargo.toml` & Workspaces** | Standard package, workspace, `toml_edit`, Edition 2021/2024 | MVP (Phase 2) | Full parity; WOLFRS settings live in `.wolfrs/config.toml` or `[*.metadata.wolfrs]` |
| **`Cargo.lock` v3 & v4** | Text TOML (`version = 4` standard in Rust 1.83+) | MVP (Phase 7) | 100% parity; normalizes `crates.io` sparse URL to git-index canonical form |
| **Sparse HTTP Registry** | `sparse+https://index.crates.io/` + `ETag`/`If-None-Match` | MVP (Phase 3) | Full parity + speculative concurrent prefetching |
| **Resolver v2 & v3 (MSRV)** | Host/target feature split; MSRV-aware fallback (v3) | MVP (Phase 4) | Full parity via `wolfrs-resolver` (`pubgrub` isolated) |
| **`.cargo/config.toml` & `CARGO_*`** | Hierarchical discovery + env overrides | MVP (Phase 2) | Preserved; `.wolfrs/config.toml` cannot downgrade enforced `Strict` security policy |
| **CLI Commands (`init`..`clean`)** | Built-in Cargo commands | MVP (Phase 8) | `wolfrs install` (no crate arg) hydrates workspace deps like Bun; `--path .` installs binary |
| **Unified `fmt`/`clippy`/`doc`/`audit`** | Separate `rustup`/`cargo-*` subcommands | Beta (Phases 11–12) | Unified directly into `wolfrs` CLI |
| **Build Orchestration** | `rustc` + static `-j` jobserver | MVP (Stage 1) -> Beta (Stage 2 `WolfPilot`) -> v1.0 (Stage 3) | Stage 1 delegates offline to `cargo`; Stage 3 native backend requires 100% parity suite pass before default |

---

## Dependencies

- [research.md](./research.md) §3 & §5
- [feature.md](./feature.md)

## Related Documents

- [command-reference.md](./command-reference.md)
- [migration-guide.md](./migration-guide.md)

## Open Questions

None.
