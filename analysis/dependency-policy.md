# WOLFRS Dependency Policy

> Status: Accepted (Design Baseline — No Implementation Yet)
> Scope: Criteria, license rules, banned crates, and approved dependency stack for building WOLFRS itself
> Last reviewed: 2026-12-04

## Purpose

Enforces [rules.md](./rules.md) Section I so WOLFRS remains fast to compile, free of unmaintained/unsafe C dependencies, and legally clean under `FPSCL-1.0` (source-available, see `LICENSE`).

## Scope

Applies to the root `Cargo.toml` and all `crates/wolfrs-*` manifests, enforced in CI via `cargo deny check` (`deny.toml`) and `cargo audit`.

---

## Design

### 1. Admission Criteria for Any New Crate

Before adding a crate to workspace dependencies, contributors must verify:
1. **License:** Permissive SPDX (`MIT`, `Apache-2.0`, `ISC`, `CC0-1.0`, `Zlib`, `Unicode-3.0`, `Apache-2.0 WITH LLVM-exception`). Weak copyleft (`MPL-2.0`) requires explicit maintainer approval and strict module isolation. Strong copyleft (`GPL-*`, `AGPL-*`) is **prohibited**.
2. **Maintenance & Advisories:** Active upstream maintenance (commits/releases or responsive security handling) and zero unresolved `RUSTSEC` advisories.
3. **Pure-Rust TLS & Git Preference:** Prefer `rustls` over `openssl-sys` / `native-tls`, `gix` over `libgit2`, `flate2` (`zlib-rs`) over C `zlib` where cross-platform builds benefit.
4. **MSRV & 5-Platform Support:** Must compile on Rust `1.89.0+` across Windows x86_64, Linux x86_64/ARM64, and macOS ARM64/x86_64.
5. **Minimal Features:** Always declare `default-features = false` on multi-feature crates (`tokio`, `reqwest`, `gix`, `rusqlite`) and enable only required features.

### 2. Explicitly Banned Crates & Alternatives

| Banned Crate | Reason | Approved Replacement |
| :--- | :--- | :--- |
| `fs2` | Unmaintained `[VERIFIED FACT]` | `std::fs::File::lock` / `lock_shared` (stabilized in Rust 1.89) |
| `openssl` / `openssl-sys` | C build/linking complexity & CVE surface | `rustls` + `rustls-platform-verifier` |
| `async-std` | Discontinued/superseded | `tokio` |
| `git2` (`libgit2-sys`) | Heavy C FFI/SSH build issues | `gix` (`gitoxide`) minimal crates |
| `futures` (full umbrella) | Compile-time bloat | `futures-util` (minimal) or `tokio::task::JoinSet` |
| `xxhash` (for integrity/CAS) | Non-cryptographic (collision risk) | `blake3` (CAS/cache) or `sha2` (registry) |

### 3. Approved Core Dependency Stack

Fully evaluated in [research.md](./research.md) §18:
- **Async & HTTP/TLS:** `tokio`, `reqwest` (`rustls`), `rustls`, `hyper` (indirect via `reqwest`).
- **Parallelism & Graphs:** `rayon` (bounded), `petgraph`.
- **Crypto & Storage:** `sha2`, `blake3`, `rusqlite` (`bundled`), `cap-std`, `tar`, `flate2`.
- **Parsing & CLI:** `clap`, `serde`, `serde_json`, `toml`, `toml_edit`, `semver`, `thiserror`, `tracing`.
- **Solver, Git & Scheduling:** `pubgrub` (**`MPL-2.0` — strictly isolated inside `wolfrs-resolver`**, see `TD-004` in [technical-decisions.md](./technical-decisions.md)), `gix` (minimal), `sysinfo`, `jobserver`.

---

## Dependencies

- [research.md](./research.md) §18 (detailed 10-point evaluations)
- [rules.md](./rules.md) Section I

## Related Documents

- [ci-cd.md](./ci-cd.md) — `cargo deny` and `cargo audit` CI enforcement
- [technical-decisions.md](./technical-decisions.md) — `TD-004` (`pubgrub` `MPL-2.0` isolation)

## Open Questions

See `OQ-05` in [open-questions.md](./open-questions.md) regarding formal `MPL-2.0` legal review prior to v1.0 binary distribution.
