# WOLFRS Technical Decisions Log (`technical-decisions.md`)

> Status: Accepted (Living ADR Log)
> Scope: Authoritative record of all major architectural decisions, trade-offs, and conflict resolutions
> Last reviewed: 2026-12-04

## Purpose

Records all non-trivial architectural and engineering decisions for WOLFRS so future contributors understand *why* choices were made and have a single place to resolve cross-document conflicts (per [agents.md](./agents.md)).

---

## Decision Log

### `TD-001` — Consolidate 18 Proposed Crates into 12 Workspace Crates
- **Status:** Accepted
- **Context:** Initial prompt proposed 18 crates (`wolfrs-installer`, `wolfrs-integrity`, `wolfrs-lockfile`, etc.), risking boilerplate, slow workspace builds, and cyclic trait friction.
- **Decision:** Adopt a 12-crate workspace ([crate-design.md](./crate-design.md)), merging integrity/installer into `wolfrs-store`, lockfile/workspace into `wolfrs-manifest`, and scheduler/resource-monitor into `wolfrs-build`.
- **Consequences:** Faster compile times and cleaner boundaries without losing separation of concerns.

### `TD-002` — Staged Compilation Architecture (Cargo -> WolfPilot -> Native `rustc` DAG)
- **Status:** Accepted
- **Context:** Immediate replacement of Cargo's entire `rustc`/`build.rs`/cross-compile engine would delay MVP usability by years.
- **Decision:** Implement 3 stages ([architecture.md](./architecture.md), [build-engine.md](./build-engine.md)): Stage 1 delegates offline builds to `cargo`; Stage 2 wraps Cargo with `WolfPilot` jobserver + telemetry; Stage 3 introduces an opt-in native `rustc` `.rmeta`-pipelined DAG + `wolfrs-cache`.
- **Consequences:** Delivers Cargo parity from MVP while isolating native backend risk behind parity gates.

### `TD-003` — Dual Hashing: Authoritative SHA-256 + Internal BLAKE3
- **Status:** Accepted
- **Context:** `crates.io` indices publish SHA-256 `cksum`s, while `blake3` provides multi-GB/s SIMD hashing for local stores and build fingerprints.
- **Decision:** Require `sha2` (SHA-256) for all registry/lockfile integrity verification and `blake3` for `wolfrs-store` file blobs and `wolfrs-cache` keys. Never substitute BLAKE3 for registry SHA-256 checks.
- **Consequences:** Dual-hashing during initial download stream adds negligible CPU overhead while dramatically accelerating local scrubbing and cache indexing.

### `TD-004` — Isolate `pubgrub` (`MPL-2.0`) Inside `wolfrs-resolver`
- **Status:** Accepted (Pending pre-v1.0 legal review `OQ-05`)
- **Context:** `pubgrub` is licensed under `MPL-2.0` whereas WOLFRS is licensed under `FPSCL-1.0` (superseding `TD-010`).
- **Decision:** Keep all `pubgrub` types and adapter code private inside `wolfrs-resolver` behind an internal `ResolverEngine` trait, never re-exporting `pubgrub` types across crate boundaries.
- **Consequences:** Simplifies compliance and enables swapping the solver backend without breaking downstream crates if required.

### `TD-005` — Require MSRV `1.89.0+` and Ban `fs2`
- **Status:** Accepted
- **Context:** `fs2` is unmaintained; Rust 1.89 stabilized `std::fs::File::lock` / `lock_shared` / `try_lock`.
- **Decision:** Set WOLFRS self-hosting MSRV to `1.89.0+` (Edition `2024`) and use `std::fs::File::lock` exclusively. (User projects compiled *by* WOLFRS can still target any older `rustup` toolchain.)
- **Consequences:** Zero third-party file-locking dependencies.

### `TD-006` — Preserve Text `Cargo.lock` v3/v4 Compatibility (Reject Binary Lockfiles)
- **Status:** Accepted
- **Context:** Bun migrated away from binary `bun.lockb` to text `bun.lock` due to diff/merge friction.
- **Decision:** Read and emit standard Cargo `Cargo.lock` v3/v4 text format, normalizing `crates.io` sparse URLs to `registry+https://github.com/rust-lang/crates.io-index`.
- **Consequences:** Teams can mix `cargo` and `wolfrs` seamlessly with zero lockfile churn.

### `TD-007` — Build-Time OS Sandboxing Over WASM-Only Proc-Macro Isolation
- **Status:** Accepted
- **Context:** Unlike npm `postinstall`, Rust runs arbitrary code at compile time via `build.rs` and `proc-macro` DLLs. Pure-WASM approaches (`watt`) break existing `crates.io` `build.rs`/`cc` workflows.
- **Decision:** Use OS-native sandboxing (`Landlock`+`seccomp-bpf` on Linux, `Seatbelt` on macOS, `Job Objects`+`AppContainer` on Windows) paired with explicit `TrustPolicy` levels (`Default`, `Trusted`, `Strict`, `Custom`).
- **Consequences:** Protects real-world `crates.io` builds with zero VM boot overhead; documented OS kernel minimums apply.

### `TD-008` — Opt-In `wolf` Short Alias Only
- **Status:** Accepted
- **Context:** Installing a short `wolf` binary unconditionally risks colliding with unrelated user tools/scripts on `PATH`.
- **Decision:** Ship `wolfrs` only by default; provide `wolfrs self install-alias` with collision detection.
- **Consequences:** Safe default installation with optional Bun-like brevity.

### `TD-009` — Pure-Rust TLS (`rustls`) and Pure-Rust Git (`gix`)
- **Status:** Accepted
- **Context:** `openssl-sys` and `libgit2-sys` cause frequent cross-compilation and Windows/musl build failures.
- **Decision:** Standardize on `reqwest` + `rustls` (+ `rustls-platform-verifier`) and minimal `gix` (`gitoxide`).
- **Consequences:** Clean 5-target builds without system OpenSSL/libgit2 installation.

### `TD-010` — Adopt Apache-2.0 as the Project License (superseded)
- **Status:** Superseded; the repository owner selected **FPSCL-1.0** (`LicenseRef-FPSCL-1.0`) via the `LICENSE` file.
- **Context:** Initial project briefing listed `MIT OR Apache-2.0` as a preference; the repository owner explicitly selected **Apache License 2.0** (`Apache-2.0`) when finalizing the repository setup.
- **Decision:** License WOLFRS under `Apache-2.0` with a root `LICENSE` file and update project manifests/specs accordingly (while continuing to evaluate `pubgrub`'s `MPL-2.0` boundary under `TD-004` / `OQ-05`).
- **Consequences:** Explicit patent grant under Apache-2.0 Section 3; workspace `Cargo.toml` must declare `license = "Apache-2.0"`.
- **Superseded by:** the repository owner selected the Fluxenite Public Source Commercial License (`FPSCL-1.0`, `license = "LicenseRef-FPSCL-1.0"`); root `LICENSE` contains the FPSCL-1.0 legal text.

---

## Related Documents

- [research.md](./research.md) §21.2 (Research Evidence Matrix)
- [open-questions.md](./open-questions.md)
- [risk-register.md](./risk-register.md)
