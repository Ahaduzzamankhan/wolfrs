# WOLFRS Download Engine Design

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Bounded HTTP/2 downloading, single-flight deduplication, streaming SHA-256/BLAKE3 hashing, retries, and resume
> Last reviewed: 2026-12-04

## Purpose

Defines `wolfrs-download`, optimizing cold dependency fetching while preventing duplicate transfers, CDN rate-limit storms, and unverified partial files.

## Scope

Covers `.crate` archive transfers and advisory/index HTTP fetching over `reqwest` + `rustls`.

---

## Design

### 1. Pipeline Architecture

```mermaid
flowchart LR
    Callers["N Concurrent Callers"] --> Map{"Single-Flight Map"}
    Map -- "In-Flight" --> Watch["Await tokio::sync::watch"]
    Map -- "New Key" --> Sem["Semaphore (default 16-32)"]
    Sem --> Client["HTTP/2 Pool (reqwest + rustls)"]
    Client --> Retry{"429 / 5xx / Stream Reset?"}
    Retry -- "Yes" --> Backoff["Jittered Backoff + Retry-After (+ Range Resume >1MiB)"]
    Backoff --> Client
    Retry -- "200 / 206" --> Stream["Stream to .part + Dual Hash (SHA-256 + BLAKE3)"]
    Stream --> Check{"SHA-256 == cksum?"}
    Check -- "Mismatch" --> Delete["Drop Guard Unlinks .part -> IntegrityError"]
    Check -- "Match" --> HandOff["Hand Verified Temp File to wolfrs-store"]
```

### 2. Core Guarantees
1. **Single-Flight Coordination:** Requests keyed by `(RegistryId, CrateName, Version, ExpectedSha256)` share one active download future via `tokio::sync::watch`.
2. **Streaming Dual-Hashing:** Reads response chunks directly through `Sha256` (authoritative verification) and `Blake3` (CAS archive fingerprint) without buffering entire `.crate` archives in RAM.
3. **Cancellation & Crash Safety:** `.part` temporary files are owned by an RAII drop guard that removes incomplete files on error or `Ctrl-C`.
4. **Protocol Security:** Rejects `https://` -> `http://` downgrade redirects; uses `rustls-platform-verifier` for OS/enterprise trust stores.
5. **Bandwidth Limiting & Range Resume (`FEAT-DL-002`):** Optional token-bucket rate cap (`--max-bandwidth`) and HTTP `Range` + `If-Match: <ETag>` resume for interrupted transfers >1 MiB—always re-hashing from byte 0 before verification.

---

## Dependencies

- `reqwest` (`rustls`), `rustls`, `tokio`, `sha2`, `blake3`
- [registry-specification.md](./registry-specification.md)

## Related Documents

- [storage-engine.md](./storage-engine.md)
- [performance-targets.md](./performance-targets.md)

## Open Questions

None.
