# WOLFRS Testing Strategy

> Status: Proposed (Design Baseline — No Tests Implemented Yet)
> Scope: Multi-layer verification strategy (unit, integration, compatibility, security, fuzz, property, Miri, concurrency)
> Last reviewed: 2026-12-04

## Purpose

Defines the comprehensive testing pyramid required to uphold [rules.md](./rules.md) Section H across all 12 crates and 5 target platforms.

## Scope

Covers local developer checks, automated CI test suites, differential Cargo compatibility suites, and adversarial security/fuzz testing.

---

## Testing Layers & Tooling (Dev/CI Only — Not Runtime Dependencies)

| Layer | Purpose | Tooling | Target Location |
| :--- | :--- | :--- | :--- |
| **Unit Tests** | Pure parser, SemVer, fingerprint, error-mapping, policy rules | `cargo-nextest` + `cargo test --doc` | Inline `#[cfg(test)]` & `tests/unit/` |
| **Property Tests** | SemVer range algebra, `Cargo.lock` round-trips, path normalization | `proptest` (dev-dep) | `tests/unit/` |
| **Integration Tests** | Mock sparse HTTP/2 registry, single-flight chaos faults, multi-process store locks | `cargo-nextest` + local mock servers | `tests/integration/` |
| **Cargo Compatibility** | Differential graph/lockfile/manifest/build comparison vs `cargo` | `cargo-nextest` + `tests/fixtures/` | `tests/compatibility/` |
| **Security & Red-Team** | Malicious `.crate` (symlink/`../`/bomb), dependency confusion, `build.rs` sandbox escape tests | `cargo-nextest` | `tests/security/` |
| **Coverage-Guided Fuzzing** | Untrusted `.crate` tar unpacker, `Cargo.toml`, `Cargo.lock`, index JSON lines | `cargo-fuzz` (`libFuzzer` + ASAN) | `fuzz/` |
| **UB & Concurrency** | Validate any `unsafe` syscalls (`clonefile`/`FICLONE`/locks) | `cargo +nightly miri nextest run` | CI Linux job |
| **Performance Regression** | Microbenchmarks & 10-scenario E2E suite | `criterion` (dev-dep) | `benches/` |

---

## Dependencies

- [rules.md](./rules.md) Section H
- [ci-cd.md](./ci-cd.md)
- [benchmarking.md](./benchmarking.md)

## Related Documents

- [compatibility-matrix.md](./compatibility-matrix.md)
- [roadmap.md](./roadmap.md) §3

## Open Questions

None.
