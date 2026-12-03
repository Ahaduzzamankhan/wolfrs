# WOLFRS System Design

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Runtime execution model, disk layout, concurrency topology, locking, and failure recovery
> Last reviewed: 2026-12-04

## Purpose

Translates [architecture.md](./architecture.md) into concrete runtime mechanics: directory layout under `~/.wolfrs/`, process and thread pools, SQLite WAL state management, file locking, and crash-safe atomicity.

## Scope

Covers single-machine runtime design across Linux, macOS, and Windows. Remote caching and distributed workers are specified separately in [remote-cache.md](./remote-cache.md) and [distributed-builds.md](./distributed-builds.md).

---

## Design

### 1. Filesystem State Layout (`$WOLFRS_HOME`, default `~/.wolfrs/`)

```text
~/.wolfrs/
├── config.toml                       # User global WOLFRS configuration
├── credentials.toml                  # Optional local tokens (0o600; prefer OS keychain)
├── registry/
│   ├── index/<registry-hash>/        # Sparse HTTP index files + ETag metadata
│   └── git/<repo-hash>/              # Bare/worktree checkouts managed by gix
├── store/v1/
│   ├── store.sqlite                  # WAL-mode CAS refcounts, manifests, GC leases
│   ├── store.sqlite-wal / -shm
│   ├── locks/<pkg-key>.lock          # Per-package std::fs::File::lock guards
│   ├── archives/sha256/<ab>/<digest>.crate
│   └── blobs/blake3/<ab>/<cd>/<digest>  # Immutable read-only (0o444) extracted files
├── cache/v1/
│   ├── cache.sqlite                  # Build unit fingerprint index
│   ├── units/blake3/<ab>/<digest>/   # Cached .rmeta, .rlib, .d outputs
│   └── build-dir/<workspace-hash>/   # Separated intermediate build artifacts
├── advisories/rustsec/               # Cached RustSec advisory-db snapshot
├── telemetry/crate_profiles.sqlite   # Strictly local WolfPilot RSS & timing history
└── bin/                              # Globally installed binaries (wolfrs install <crate>)
```

### 2. Concurrency & Threading Topology

1. **Tokio Async Runtime (Owned by `wolfrs-cli`):** Handles HTTP/2 registry fetches, `.crate` streaming downloads, single-flight `watch` coordination, and `WolfPilot` timer polling (`250–500 ms` intervals).
2. **Blocking / CPU Pool (`spawn_blocking` + bounded `rayon`):** Performs tar decompression, BLAKE3 bulk file hashing, `gix` git fetches, and SQLite transactions off the Tokio worker threads.
3. **Subprocess Pool (`WolfPilot`):** Controls spawned `cargo`, `rustc`, `build.rs`, and linker processes via GNU `make` jobserver (`jobserver` crate) and OS-level memory/CPU budgets. Total active threads across Rayon + `rustc` codegen units are coordinated so the host is never oversubscribed.

### 3. Crash Recovery & Multi-Process Atomicity

- **Advisory Locks (`std::fs::File::lock`):** Every write to `store/v1/` package slots, `store.sqlite` GC, or `Cargo.lock` acquires an advisory lock on a dedicated `.lock` file.
- **Atomic Staging:** Downloads stream into `*.part` files guarded by an RAII drop handler that deletes incomplete `.part` files on cancellation (`Ctrl-C`) or error. Extractions stage into a unique temp directory inside `store/v1/tmp/` before moving blobs and committing SQLite rows in one transaction.
- **SQLite Consistency:** Uses `PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON; PRAGMA trusted_schema = OFF;` with bounded `SQLITE_BUSY` backoff.

---

## Dependencies

- [architecture.md](./architecture.md)
- [storage-engine.md](./storage-engine.md)
- [download-engine.md](./download-engine.md)
- [wolfpilot-design.md](./wolfpilot-design.md)

## Related Documents

- [cross-platform-support.md](./cross-platform-support.md) — OS filesystem, path, and locking nuances
- [error-handling.md](./error-handling.md) — Failure taxonomy and exit codes

## Open Questions

See `OQ-01` (Cargo source projection vs. hardlink cache) in [open-questions.md](./open-questions.md).
