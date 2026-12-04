# Changelog

All notable changes are documented here. The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Fixed
- `wolfrs-download` single-flight no longer hangs followers: the leader's terminal outcome is published through a `watch` channel that stores its value, replacing the `Notify::notify_waiters` wait that lost wakeups. Followers now receive their own destination (copying the leader's verified file) and the leader's failure is reported instead of blocking.

### Added
- `wolfrs tree` / `wolfrs metadata` resolve against the sparse index (bounded, concurrent `FEAT-RES-002` prefetch) with an explicit stderr note when falling back to workspace-only resolution.
- `--offline` / `--frozen` resolve from the warm index cache without opening a socket.
- Download: per-read and response-header idle timeouts, `sync_all` before commit, RAII `.part` and in-flight cleanup on cancellation, committed-artifact reuse, 100-artifact benchmark harness (`--ignored`).
- Download tests: exactly-one-GET for 50 concurrent callers, follower fan-out, 429/`Retry-After`, 503, truncated stream, single-byte corruption, oversized body, stalled stream, cancellation cleanup.
- HTTP/2 with the platform root store enabled for the shared `reqwest` client.

## [0.1.0-alpha] - 2026-12-04

### Added
- Phase 0: architecture/feature/roadmap specs under `analysis/`.
- Phase 1: `wolfrs-core`, `wolfrs-diagnostics`, `wolfrs-cli`, `clap`, error/exit contract, CI.
- Phase 2: `wolfrs-config`, `wolfrs-manifest`, hierarchical config, `toml_edit`, workspace inheritance, `init`/`new`/`config`, `Cargo.lock` v3/v4.
- Phase 3: `wolfrs-registry`, sparse HTTP, `ETag`, offline, `info`/`search`.
- Phase 4: `wolfrs-resolver`, `pubgrub` isolated, `SemverRange`, `pubgrub::resolve`, `proptest`, `petgraph`, `wolfrs tree`, `wolfrs metadata`.
- Phase 5: `wolfrs-download`, single-flight, dual SHA-256 + BLAKE3, `.part`, backoff, `Retry-After`, oversized/downgrade rejection.

### Security
- Credential redaction; `deny.toml`; HTTPS-only; no `.unwrap()` in production.
