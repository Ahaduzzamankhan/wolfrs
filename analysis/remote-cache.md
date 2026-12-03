# WOLFRS Remote Artifact Cache Protocol

> Status: Draft (P3 Future Research — `FEAT-CACHE-002`)
> Scope: Authenticated HTTP/S3-compatible shared build cache with cryptographic anti-poisoning verification
> Last reviewed: 2026-12-04

## Purpose

Specifies the P3 shared remote build cache (`FEAT-CACHE-002`) extending [build-cache.md](./build-cache.md) for CI pipelines and engineering teams while preventing unauthenticated cache poisoning (`T7` in [threat-model.md](./threat-model.md)).

## Scope

Covers remote cache lookup/upload flow, signature/HMAC envelope verification, and read-only vs. write-capable CI tokens.

---

## Design

### 1. Anti-Poisoning Architecture
- **Content Keying:** Uses exact BLAKE3 unit fingerprints from [fingerprinting.md](./fingerprinting.md).
- **Cryptographic Attestation:** Every uploaded cache bundle (`metadata.json` + `.rmeta`/`.rlib`) carries an HMAC-SHA256 or asymmetric signature (e.g., CI OIDC / team signing key).
- **Verification on Restore:** Clients verify both the signature/trust key and the uncompressed BLAKE3 digests *before* materializing artifacts into local `build-dir`. Unsigned or mismatched entries are rejected and compiled locally cleanly.
- **Least-Privilege CI:** Pull-request builds from untrusted forks receive **read-only** cache access; only protected branch builds hold **write** signing keys.
- **Fault Tolerance:** Network timeouts (`<= 2s` connect / bounded transfer) degrade silently to local compilation.

---

## Dependencies

- [build-cache.md](./build-cache.md)
- [fingerprinting.md](./fingerprinting.md)
- [download-engine.md](./download-engine.md)

## Related Documents

- [distributed-builds.md](./distributed-builds.md)
- [threat-model.md](./threat-model.md) (`T7`)

## Open Questions

None; intentionally scoped for P3 post-v1.0.
