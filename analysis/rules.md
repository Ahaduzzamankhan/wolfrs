# WOLFRS Engineering Rules (`rules.md`)

> Status: Accepted
> Scope: Mandatory coding, architecture, concurrency, security, testing, and change-discipline rules for all WOLFRS contributors and AI agents
> Last reviewed: 2026-12-04

## Purpose

This document is the authoritative engineering rulebook for **WOLFRS** (`wolfrs`). Every human contributor and AI coding agent MUST read and obey these rules before inspecting, planning, creating, modifying, refactoring, or reviewing any implementation code.

## Scope

Applies to all Rust crates (`crates/wolfrs-*`), tests (`tests/`), benchmarks (`benches/`), build scripts, and CI automation in the WOLFRS repository.

---

## A. Code Quality

1. Write production-quality Rust targeting MSRV `1.89.0+` and Edition `2024`.
2. Prefer simple, explicit, maintainable implementations over clever or opaque constructs.
3. Avoid unnecessary abstractions and premature optimization.
4. Follow Rust API design guidelines (`Debug`, `Display`, `Clone`, `PartialEq`, `Eq`, `From`/`TryFrom` where idiomatic, clear ownership/borrowing).
5. Use strong newtypes and enums (`PackageId`, `SourceId`, `Sha256Digest`, `Blake3Digest`, `TrustPolicy`) instead of raw `String`s, tuples, or loosely structured maps.
6. Handle every `Result` and `Option` explicitly; convert subsystem errors cleanly into `wolfrs_core::WolfError`.
7. Avoid unnecessary `.clone()`, heap allocations, lock contention, and buffer copies on hot paths.
8. Do **not** use `.unwrap()`, `.expect()`, `panic!()`, `todo!()`, or `unimplemented!()` in production code paths (`crates/wolfrs-*` outside `#[cfg(test)]`) without a documented invariant justification vetted by code review (`clippy::unwrap_used = "deny"`, `clippy::expect_used = "deny"`, `clippy::panic = "deny"`).
9. Avoid `unsafe` Rust (`#![deny(unsafe_code)]` at workspace level). Any strictly necessary `unsafe` block (e.g., OS sandboxing or `clonefile`/`FICLONE` syscalls) requires a `// SAFETY:` comment proving all preconditions, an isolated module boundary, and Miri/unit test coverage.
10. Do not introduce any dependency without evaluating maintenance, security advisories, license compatibility, MSRV, and actual functional need against [dependency-policy.md](./dependency-policy.md).

## B. Function Reuse and Duplication

1. Before writing a new function, search the existing codebase for an equivalent helper or utility.
2. Reuse existing functions, modules, and `wolfrs-core` primitives whenever their behavior fits.
3. Never duplicate logic across CLI subcommands, modules, or crates.
4. Extract genuinely shared logic into a focused reusable function or module.
5. Do not create single-use abstractions unless they materially improve readability or enforce a security/type invariant.
6. Keep functions focused with one clear responsibility, shallow nesting, and early returns.
7. Avoid excessively long functions and deeply nested `match`/`if` trees.
8. Do not create multiple functions performing essentially the same operation under slightly different names.

## C. Dead Code Prohibition

1. Do not leave unused functions, variables, imports, modules, dependencies, or Cargo feature flags in the tree.
2. Do not retain obsolete implementations after replacing them.
3. Do not add placeholder implementations that silently pretend to succeed; unimplemented planned features must return `WolfError::NotImplemented` or remain documented in [roadmap.md](./roadmap.md).
4. Do not use `#[allow(dead_code)]` to hide unfinished or unused code.
5. Delete unused code immediately when it is no longer needed.
6. Document planned-but-unimplemented capabilities in `analysis/` rather than leaving misleading stub code.

## D. Comments and Documentation

1. Keep comments minimal, concise, and high-signal.
2. Do not explain *what* obvious code does; prefer clear variable/function names.
3. Comments must explain *why*, critical invariants, safety assumptions, non-obvious algorithms, or Cargo compatibility workarounds.
4. Do not write comments that merely restate the syntax of the next line.
5. Do not generate verbose boilerplate doc blocks on private internal helpers.
6. All public structs, enums, traits, modules, and functions **must** have clear Rust doc comments (`///`).
7. Explicitly document complex algorithms (e.g., PubGrub feature splitting, `WolfPilot` throttling), security boundaries (`cap-std`, OS sandboxes), and lock ordering invariants.

## E. Rust Architecture

1. Maintain crisp crate boundaries across the 12 approved crates defined in [architecture.md](./architecture.md) and [crate-design.md](./crate-design.md).
2. Circular crate dependencies are strictly forbidden.
3. Keep CLI parsing (`wolfrs-cli`), configuration (`wolfrs-config`), manifests/lockfiles (`wolfrs-manifest`), registry transport (`wolfrs-registry`), solver (`wolfrs-resolver`), download (`wolfrs-download`), storage (`wolfrs-store`), security (`wolfrs-security`), build orchestration (`wolfrs-build`), artifact caching (`wolfrs-cache`), and diagnostics (`wolfrs-diagnostics`) cleanly decoupled.
4. Keep business logic completely independent of terminal formatting, ANSI colors, `stdout`/`stderr`, and `std::process::exit`.
5. Avoid unnecessary global mutable state (`static mut`, lazy global singletons holding runtime config).
6. Introduce traits where multiple implementations or test doubles add real value (`RegistryBackend`, `MaterializeBackend`, `SandboxBackend`); do not add traits solely for ceremony.
7. Keep public crate APIs minimal, explicit, and stable.

## F. Async and Concurrency

1. Use `tokio` async execution where I/O concurrency provides measurable value (registry index fetches, HTTP/2 downloads, subprocess telemetry); keep synchronous CPU/file pipelines simple.
2. Never perform blocking operations (tar extraction, `std::fs` heavy I/O, SQLite queries, `gix` git calls, bulk BLAKE3 hashing) on async worker threads—offload to `tokio::task::spawn_blocking` or a `WolfPilot`-bounded `rayon` pool.
3. Bound all concurrent downloads, index prefetches, and file operations with explicit semaphores or `buffer_unordered(limit)`.
4. Never spawn detached/unbounded tasks (`tokio::spawn` without lifecycle tracking or cancellation).
5. Handle cancellation (`Ctrl-C`), request timeouts, jittered retries, and graceful shutdown cleanly, deleting partial `.part` files via RAII drop guards.
6. Never hold `std::sync::Mutex` or advisory file locks across `.await` points unless an async-aware lock is explicitly justified and deadlock-free.
7. Use single-flight coordination (`watch` / broadcast channels) to deduplicate concurrent requests for the same crate archive or index entry.
8. Respect Cargo's GNU `make` jobserver protocol (`CARGO_MAKEFLAGS`) whenever delegating or wrapping compilation.

## G. Security and Reliability

1. Validate and bound all external inputs (CLI args, manifests, lockfiles, registry JSON lines, HTTP headers, archive sizes).
2. Treat registry metadata, `.crate` archives, remote manifests, `build.rs`, and `proc-macro` crates as untrusted by default.
3. Prevent path traversal, symlink/hardlink escapes, Windows reserved filename traps, and decompression bombs by extracting strictly inside `cap-std` directory handles.
4. Verify authoritative SHA-256 checksums on all downloaded `.crate` files against registry metadata/lockfiles, and verify BLAKE3 integrity on CAS/cache operations.
5. Never execute `build.rs` or `proc-macro` crates under the assumption they are harmless; enforce the active `TrustPolicy` (`Default`, `Trusted`, `Strict`, `Custom`) before compilation or `check`/`doc`/`test`.
6. Never leak registry bearer tokens, `Authorization` headers, or credentials into logs, error messages, JSON events, or telemetry databases.
7. Perform store writes, lockfile updates, config edits, and binary replacements atomically (temp file + `fsync` where required + atomic rename + `std::fs::File::lock`).
8. Never silently ignore, swallow, or downgrade security errors.

## H. Testing Requirements

1. Every new feature or subsystem change requires unit and/or integration tests.
2. Every fixed bug requires a dedicated regression test reproducing the failure prior to the fix.
3. Explicitly test error paths, corrupted inputs, network faults, permission/lock failures, and boundary conditions.
4. Use unit tests for pure logic, integration tests for multi-crate flows, and differential compatibility tests against `cargo` for manifest/lockfile/resolver/build parity.
5. Add Criterion or end-to-end benchmarks in `benches/` for performance-critical changes.
6. Never weaken assertions, skip failing tests, or delete tests merely to make CI green.
7. Never report tests as passing unless they were actually executed after the final edit; state exact commands, scope, and platform.

## I. Dependency Policy

1. Prefer `std` (e.g., `std::fs::File::lock`) or existing workspace crates over adding new dependencies.
2. Avoid overlapping libraries performing the same role (e.g., never mix `openssl`/`native-tls` with `rustls`, or `fs2` with `std::fs::File::lock`).
3. Evaluate security advisories (`cargo audit`), maintenance status, SPDX license (`cargo deny check`), MSRV, and 5-platform support before adopting any crate (see [dependency-policy.md](./dependency-policy.md)).
4. Constrain dependencies with `default-features = false` and minimal feature flags; keep `Cargo.lock` committed.
5. Never pull a large umbrella crate for a small helper function.

## J. Performance

1. Measure with reproducible benchmarks before optimizing.
2. Avoid speculative micro-optimizations that complicate code without measured impact.
3. Benchmark realistic Cargo/crates.io workloads (cold/warm install, incremental rebuild, low-memory build), not synthetic toy cases alone.
4. Eliminate redundant filesystem walks, repeated TOML/lockfile parsing, duplicate network fetches, and double hashing.
5. Keep memory and concurrency bounded (`WolfPilot` budgets, streaming tar/hashing without full archive buffering).
6. Never sacrifice correctness, security, or Cargo compatibility for benchmark numbers.

## K. Change Discipline

Before modifying code:
1. Understand the existing implementation and relevant specification in `analysis/`.
2. Identify the true root cause of the issue.
3. Search the workspace for existing reusable helpers.
4. Check affected crates, trait contracts, and dependency edges.
5. Plan the smallest, cleanest correct change.

After modifying code:
1. Run `cargo fmt --all --check` (or `cargo fmt --all`).
2. Run relevant `cargo nextest run` and `cargo test --doc` suites.
3. Run `cargo clippy --workspace --all-targets -- -D warnings`.
4. Run `cargo check --workspace --all-targets` and `cargo deny check`.
5. Inspect the complete `git diff`.
6. Remove any temporary files, debug prints, or dead code.
7. Report accurately what changed, which commands ran, and their observed results.

Never make unrelated edits merely because they are convenient.

---

## Related Documents

- [agents.md](./agents.md) — Agent responsibilities, workflows, and coordination protocol
- [architecture.md](./architecture.md) — Approved 12-crate system architecture
- [coding-standards.md](./coding-standards.md) — Detailed Rust style, lints, and formatting guide
- [dependency-policy.md](./dependency-policy.md) — Approved crate stack and vetting criteria
- [technical-decisions.md](./technical-decisions.md) — Record of architectural decisions and conflict resolutions

## Open Questions

Track unresolved rule or licensing questions (such as `pubgrub` `MPL-2.0` binary distribution review) in [open-questions.md](./open-questions.md).
