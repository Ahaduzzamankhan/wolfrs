# WOLFRS Build Engine Specification (`wolfrs-build`)

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Staged compilation orchestration (`Stage 1` Cargo delegation -> `Stage 2` WolfPilot wrapper -> `Stage 3` native `rustc` DAG)
> Last reviewed: 2026-12-04

## Purpose

Defines `wolfrs-build` (`TD-002`), orchestrating `build`, `check`, `run`, `test`, `bench`, `doc`, `fix`, `fmt`, `clippy`, and `clean` while never replacing `rustc`.

## Scope

Covers compilation stages, `build.rs` handling, `proc-macro` pipelining, toolchain invocation (`rustfmt`, `clippy`, `rustdoc`, `nextest`), and linker selection.

---

## Design

### 1. Three-Stage Evolution (`TD-002`)

```mermaid
flowchart LR
    S1["Stage 1 (MVP): Hydrated Offline Cargo Delegation"] --> S2["Stage 2 (Beta): WolfPilot Jobserver + Wrapper + build-dir"]
    S2 --> S3["Stage 3 (v1.0): Native rustc .rmeta DAG + wolfrs-cache + OS Sandbox"]
```

- **Stage 1 (`CargoDelegationBackend`):** Resolves & hydrates dependencies via `wolfrs-store`, runs `wolfrs-security` policy gate, generates temporary offline source-replacement config, and invokes `cargo --offline` (guaranteeing zero Cargo network fetches).
- **Stage 2 (`WolfPilot` Interposition):** Lightweight `RUSTC_WRAPPER` admission gate (Cargo keeps its own GNU `make` jobserver; WOLFRS does not host one because the `jobserver` crate exposes no safe way to publish a client's auth string), sets `build-dir` separation and linker flags (`rust-lld` / `mold` / `wild`), records local crate RSS/timings, and supports `sccache` interop without double-wrapping.
- **Stage 3 (`NativeRustcBackend`, opt-in -> default after parity gate):** Lowers resolved graph into `Unit` DAG (`petgraph`), invokes `build.rs` inside OS sandboxes (`cargo::` directive parser + `OUT_DIR`), launches `rustc` with `--emit=metadata,link` pipelining, and restores/stores deterministic units in `wolfrs-cache`.

### 2. Tooling & Linker Integration
- **Linkers:** Defaults to `rust-lld` (`x86_64-unknown-linux-gnu` default in Rust 1.90+) or platform native linker (`ld_prime` macOS, MSVC/`lld-link` Windows); supports declarative opt-in for `mold` / `wild` resolved strictly via trusted `PATH` directories (never `.`).
- **Developer Tools:** Integrates `rustfmt` (`wolfrs fmt`), `clippy-driver` (`wolfrs clippy`), `rustdoc` (`wolfrs doc`), and optional `cargo-nextest` (`wolfrs test --runner nextest` + `cargo test --doc`).

---

## Dependencies

- [architecture.md](./architecture.md)
- [wolfpilot-design.md](./wolfpilot-design.md)
- [build-cache.md](./build-cache.md)
- [sandboxing.md](./sandboxing.md)

## Related Documents

- [scheduler-design.md](./scheduler-design.md)
- [compilation-optimization.md](./compilation-optimization.md)
- [incremental-builds.md](./incremental-builds.md)

## Open Questions

See `OQ-01` and `OQ-03` in [open-questions.md](./open-questions.md).
