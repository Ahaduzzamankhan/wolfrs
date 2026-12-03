# WOLFRS Authoritative References

> Status: Accepted (Verified 2026-12-04)
> Scope: Canonical bibliography of official documentation, specifications, repositories, and tools cited across `analysis/`
> Last reviewed: 2026-12-04

## Purpose

Centralizes verified external references (access date **2026-12-04**) so specifications cite authoritative sources without duplicating bibliographies.

---

## Official Rust, Cargo & `crates.io` Sources

- The Cargo Book: `https://doc.rust-lang.org/cargo/`
- Cargo Commands Reference: `https://doc.rust-lang.org/cargo/commands/index.html`
- Cargo Dependency Resolver (v2 & MSRV-aware v3): `https://doc.rust-lang.org/cargo/reference/resolver.html`
- Cargo Registries & Sparse Index Protocol: `https://doc.rust-lang.org/cargo/reference/registries.html` and `https://doc.rust-lang.org/cargo/reference/registry-index.html`
- Cargo Lockfile (`Cargo.lock` v3/v4): `https://doc.rust-lang.org/cargo/reference/lockfile.html`
- Cargo Build Scripts (`build.rs`): `https://doc.rust-lang.org/cargo/reference/build-scripts.html`
- Cargo Build Cache & `build-dir`: `https://doc.rust-lang.org/cargo/reference/build-cache.html`
- Cargo Configuration & Env Vars: `https://doc.rust-lang.org/cargo/reference/config.html` and `https://doc.rust-lang.org/cargo/reference/environment-variables.html`
- Cargo Source Repository: `https://github.com/rust-lang/cargo`
- `crates.io` & Sparse Index: `https://crates.io/` and `https://index.crates.io/`
- Rust Blog (Rust 1.89 `std::fs::File::lock`, Rust 1.90 `rust-lld` default on `x86_64-unknown-linux-gnu`): `https://blog.rust-lang.org/`

## Package Managers, Linkers, Caching & Security Sources

- Bun Package Manager Docs & Repo: `https://bun.com/docs/pm/cli/install` and `https://github.com/oven-sh/bun`
- Mozilla `sccache`: `https://github.com/mozilla/sccache`
- `BLAKE3`: `https://github.com/BLAKE3-team/BLAKE3`
- `mold`, `wild`, and LLVM `lld`: `https://github.com/rui314/mold`, `https://github.com/davidlattimore/wild`, `https://lld.llvm.org/`
- RustSec, `cargo-audit`, `cargo-deny`: `https://rustsec.org/` and `https://github.com/EmbarkStudios/cargo-deny`
- `crates.io` Trusted Publishing (RFC 3691) & Provenance RFCs: `https://rust-lang.github.io/rfcs/`
- Core Rust Crates (`tokio`, `reqwest`, `rustls`, `hyper`, `petgraph`, `rusqlite`, `sysinfo`, `cap-std`, `pubgrub`, `gix`, `toml_edit`, `semver`, `jobserver`, `tar`, `flate2`, `clap`): `https://crates.io/`
- Testing & Verification Tools (`cargo-nextest`, `proptest`, `cargo-fuzz`, `criterion`, `miri`): `https://nexte.st/`, `https://github.com/rust-lang/miri`

---

## Related Documents

- [research.md](./research.md) §24 (detailed research annotations and findings)
- [dependency-policy.md](./dependency-policy.md)
