# Changelog

All notable changes are documented here. The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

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
