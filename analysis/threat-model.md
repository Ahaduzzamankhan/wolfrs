# WOLFRS Threat Model

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Assets, threat actors, attack surfaces, and concrete mitigations across package management and Rust builds
> Last reviewed: 2026-12-04

## Purpose

Enumerates concrete supply-chain, filesystem, network, and compile-time threats against Rust developers and CI runners using `wolfrs`, mapping each threat to its responsible mitigation.

## Scope

Covers local workstations, CI/CD runners, registry interactions, `.crate` archive ingestion, `build.rs`/`proc-macro` execution, and artifact caches.

---

## Threat Matrix

| ID | Threat | Attack Vector | Impact | Primary Mitigation |
| :--- | :--- | :--- | :--- | :--- |
| **T1** | Malicious `build.rs` or `proc-macro` | Compromised crate reads `~/.ssh`/`~/.aws` or phones home during `build`/`check`/`doc` | Credential theft / RCE | [trust-policy.md](./trust-policy.md) + [sandboxing.md](./sandboxing.md) |
| **T2** | Archive Path Traversal / Symlink Pivot | Crafted `.crate` tarball uses `../`, Windows `CON`, or symlink-then-write to overwrite host files | Arbitrary file write / privilege escalation | `cap-std` confinement + reject all symlinks/hardlinks ([storage-engine.md](./storage-engine.md)) |
| **T3** | Dependency Confusion | Private internal crate name shadowed by public crate on `crates.io` | Malicious code substitution | Strict single-registry scoping (`[registries]`, no cross-registry fallback) |
| **T4** | Lockfile Tampering | PR subtly alters `Cargo.lock` `source` URL or `checksum` | Compromised dependency download | Cross-check `Cargo.lock` `checksum` against index `cksum`; `--locked` in CI |
| **T5** | MITM / TLS Downgrade | HTTP redirect downgrade or rogue cert on registry/download | Tampered crate/index | HTTPS-only `rustls` + platform verifier; reject `https` -> `http` redirects; mandatory SHA-256 |
| **T6** | Known Vulnerable / Unsound Crate | Transitive dependency with RustSec CVE or memory-unsoundness advisory | Runtime exploit / UB | Built-in `wolfrs audit` + pre-build RustSec policy gate |
| **T7** | Cache Poisoning | Tampered `.rlib`/`.rmeta` in shared local or remote `wolfrs-cache` | Backdoored binary output | Read-only CAS blobs (`0o444`), BLAKE3 restore verification, signed remote cache ([remote-cache.md](./remote-cache.md)) |
| **T8** | CWD Binary Hijacking | Malicious `./mold`, `./cargo`, or `./rustc` inside untrusted repo directory | Arbitrary execution on `wolfrs build` | Resolve toolchain/linkers strictly via trusted `PATH` excluding `.` and absolute system dirs |
| **T9** | Decompression / Parser DoS | Gzip tar bomb or giant `Cargo.toml` exhausting disk/RAM | Host DoS | Stream size caps (`10 MiB` manifest cap, bounded tar entry/byte limits) |

---

## Dependencies

- [security-architecture.md](./security-architecture.md)

## Related Documents

- [trust-policy.md](./trust-policy.md)
- [sandboxing.md](./sandboxing.md)
- [supply-chain-security.md](./supply-chain-security.md)

## Open Questions

None.
