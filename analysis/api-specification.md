# WOLFRS Internal & Public API Specification

> Status: Proposed (Design Baseline — No Implementation Yet)
> Scope: Rust crate public types, core traits, JSON schema contracts, and IPC interfaces
> Last reviewed: 2026-12-04

## Purpose

Defines the stable Rust interfaces between the 12 WOLFRS workspace crates ([crate-design.md](./crate-design.md)) and machine-readable JSON outputs (`wolfrs metadata`, `--message-format=json`).

## Scope

Covers cross-crate domain types, async/sync trait boundaries, and external JSON contracts. Implementation must follow [rules.md](./rules.md) Sections A & E.

---

## Design

### 1. Core Domain Types (`wolfrs-core`)

```rust
pub struct PackageId { pub name: CrateName, pub version: semver::Version, pub source: SourceId }
pub enum SourceId { Registry(Url), Git { url: Url, reference: GitRef, rev: Option<String> }, Path(PathBuf) }
pub struct Sha256Digest([u8; 32]);
pub struct Blake3Digest([u8; 32]);
pub struct TargetTriple(String);
pub enum ResourceProfile { Fast, Balanced, LowResource }
pub enum TrustPolicyMode { Default, Trusted, Strict, Custom }
```

### 2. Primary Trait Contracts

1. **`RegistryBackend` (`wolfrs-registry`):**
   - `async fn config(&self) -> Result<RegistryConfig, RegistryError>`
   - `async fn fetch_index(&self, name: &CrateName) -> Result<Vec<IndexVersion>, RegistryError>`
   - `async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>, RegistryError>`
2. **`ResolverEngine` (`wolfrs-resolver`):**
   - `async fn resolve(&self, req: ResolveRequest<'_>) -> Result<ResolvedGraph, ResolveError>`
   - Hides `pubgrub` (`MPL-2.0`) internals completely (`TD-004`).
3. **`MaterializeBackend` (`wolfrs-store`):**
   - `fn materialize_package(&self, pkg: &StoredPackage, dest: &Path, mode: MaterializeMode) -> Result<MaterializeStats, StoreError>`
4. **`SandboxBackend` (`wolfrs-security`):**
   - `fn apply_and_spawn(&self, cmd: &mut CommandSpec, policy: &CompiledSandboxPolicy) -> Result<ChildHandle, SecurityError>`
5. **`BuildBackend` (`wolfrs-build`):**
   - `async fn execute(&self, plan: BuildPlan) -> Result<BuildReport, BuildError>`

### 3. Machine-Readable JSON Schemas

- **`wolfrs metadata --format-version 1`:** Must match `cargo metadata --format-version 1` schema (`packages`, `workspace_members`, `workspace_default_members`, `resolve`, `target_directory`, `workspace_root`, `version: 1`) so tools like `rust-analyzer` interoperate seamlessly.
- **`--message-format=json` (NDJSON):** Every line includes `{ "schema_version": 1, "timestamp_ms": u64, "subsystem": "...", "event": "...", "payload": { ... } }`. Compiler diagnostics forward `rustc`'s native `--error-format=json` objects under `subsystem: "rustc"`.

---

## Dependencies

- [crate-design.md](./crate-design.md)
- [error-handling.md](./error-handling.md)

## Related Documents

- [cli-specification.md](./cli-specification.md)
- [registry-specification.md](./registry-specification.md)
- [resolver-design.md](./resolver-design.md)

## Open Questions

None.
