# WOLFRS Registry Specification

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: `RegistryBackend` trait, sparse HTTP (`crates.io`) protocol, ETag caching, Git/vendor registries, and scope isolation
> Last reviewed: 2026-12-04

## Purpose

Specifies `wolfrs-registry`, enabling Cargo-compatible sparse HTTP, Git, local-vendor, and offline registries behind a replaceable backend interface without fragmenting the ecosystem with a new public registry.

## Scope

Covers `crates.io` (`sparse+https://index.crates.io/`), private sparse/Git registries, authentication providers, and publish/yank APIs.

---

## Design

### 1. Sparse HTTP Protocol (`[VERIFIED FACT]` Cargo Specification)
- **Root `config.json`:** Parses `dl` template (`{crate}`, `{version}`, `{prefix}`, `{lowerprefix}`, `{sha256-checksum}`), `api` URL, and `auth-required` flag.
- **Prefix Routing:** `1/<c>`, `2/<cc>`, `3/<c>/<ccc>`, `<aa>/<bb>/<crate>` (`{lowerprefix}` lowercased).
- **Index Cache & Conditional Requests:** Stores `ETag` (priority) and `Last-Modified` in `~/.wolfrs/registry/index/`. Sends `If-None-Match` / `If-Modified-Since` and reuses cached lines on `304 Not Modified`.
- **Line Schema:** Parses `name`, `vers`, `deps`, `cksum` (SHA-256), `features`, `features2`, `yanked`, `links`, `rust_version`.

### 2. Replaceable `RegistryBackend` & Scope Isolation

```mermaid
flowchart LR
    Resolver["wolfrs-resolver"] --> Trait["RegistryBackend Trait"]
    Trait --> Sparse["SparseHttpRegistry (Default)"]
    Trait --> Git["GitIndexRegistry (gix)"]
    Trait --> Vendor["LocalVendorRegistry"]
    Trait --> Offline["OfflineCacheBackend"]
```

- **Anti-Dependency-Confusion Rule:** Every dependency specifies a single explicit registry (`crates.io` by default, or named `[registries.<name>]`). A lookup failure in a private registry **must never** fall back to `crates.io`.
- **Transport Security:** Enforces HTTPS (`rustls`) by default; plain HTTP requires explicit configuration for local test registries.
- **Credentials & Publishing:** Integrates `registry.global-credential-providers` (`cargo:token`, OS keychain) and supports `crates.io` v1 publish/yank/search/info APIs (compatible with OIDC Trusted Publishing tokens).

---

## Dependencies

- `reqwest` (`rustls`), `rusqlite`, `gix`, `serde_json`
- [configuration.md](./configuration.md)
- [dependency-policy.md](./dependency-policy.md)

## Related Documents

- [research.md](./research.md) §5 & §7
- [resolver-design.md](./resolver-design.md)
- [supply-chain-security.md](./supply-chain-security.md)

## Open Questions

None.
