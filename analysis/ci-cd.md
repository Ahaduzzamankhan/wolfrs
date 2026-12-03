# WOLFRS CI/CD Pipeline Specification

> Status: Proposed (Design Baseline — No CI Pipeline Committed Yet)
> Scope: 5-platform GitHub Actions verification matrix, security/Miri/fuzz gates, and release automation triggers
> Last reviewed: 2026-12-04

## Purpose

Defines the continuous integration and delivery pipeline enforcing [rules.md](./rules.md) and [roadmap.md](./roadmap.md) quality gates across all 5 Tier-1 platforms.

## Scope

Covers pull-request checks, nightly fuzz/Miri/benchmark runs, and tagged release builds.

---

## Design

### 1. Pull Request Matrix (Mandatory Gates)
Runs on: `ubuntu-latest` (`x86_64`), `ubuntu-24.04-arm` (`aarch64`), `windows-latest` (`x86_64`), `macos-14` (`aarch64`), `macos-13`/`macos-15-intel` (`x86_64`).

1. `cargo fmt --all --check` (Linux runner)
2. `cargo clippy --workspace --all-targets -- -D warnings` (all 5 targets)
3. `cargo nextest run --workspace` + `cargo test --workspace --doc` (all 5 targets)
4. `cargo deny check` + `cargo audit` (Linux runner)
5. Compatibility & security integration suites (`tests/compatibility/`, `tests/security/`)

### 2. Scheduled Nightly Jobs (Linux / Multi-OS)
- `cargo +nightly miri nextest run -p wolfrs-store -p wolfrs-security` (UB verification for any `unsafe` blocks).
- `cargo fuzz run` (`fuzz_crate_extract`, `fuzz_manifest_parse`, `fuzz_lockfile_parse` with time budget).
- End-to-end benchmark smoke run tracking performance regressions against baseline commits.

---

## Dependencies

- [testing-strategy.md](./testing-strategy.md)
- [dependency-policy.md](./dependency-policy.md)

## Related Documents

- [release-engineering.md](./release-engineering.md)
- [cross-platform-support.md](./cross-platform-support.md)

## Open Questions

None.
