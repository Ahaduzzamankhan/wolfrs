# WOLFRS GitHub Governance, CI & Release Build Rules (`github.md`)

> Status: Accepted (GitHub Repository & Release Policy)
> Scope: GitHub repository rules, branch protection, PR standards, GitHub Actions CI matrix, and automated release builds for WOLFRS
> Last reviewed: 2026-12-04

## Purpose

Defines the authoritative **GitHub rules**, **CI workflow gates**, and **multi-platform release build pipeline** for the private `wolfrs` repository, complementing [`analysis/rules.md`](./analysis/rules.md), [`analysis/ci-cd.md`](./analysis/ci-cd.md), and [`analysis/release-engineering.md`](./analysis/release-engineering.md).

---

## 1. Repository Metadata & Visibility

- **Visibility:** `private` (until explicitly promoted to public by the repository owner).
- **Default Branch:** `main`.
- **Description:**
  > High-performance, security-first, Cargo-compatible Rust package manager, adaptive build orchestrator (WolfPilot), and unified developer toolchain.
- **Topics:**
  `rust`, `cargo`, `package-manager`, `crates-io`, `build-system`, `toolchain`, `developer-tools`, `supply-chain-security`, `content-addressable-storage`, `cli`

---

## 2. New GitHub Rules (Repository & Contributor Ruleset)

All contributors and AI agents operating against GitHub **must** obey these rules:

1. **Protected `main` Branch Rules:**
   - Never push directly to `main` once initial Phase 0 bootstrap is committed; all changes enter via Pull Requests from `feat/*`, `fix/*`, `sec/*`, `perf/*`, or `docs/*` branches.
   - Require all mandatory CI status checks to pass before merge (never bypass or weaken failing checks).
   - Require all PR review conversations to be resolved before merging.
   - Disallow force-pushes (`git push --force`) and branch deletion on `main`.
   - Require linear history (squash or rebase merge) with Conventional Commit titles: `<type>(<scope>): <imperative summary>`.
2. **Pull Request Discipline:**
   - Every PR must reference a `FEAT-*` ID from [`analysis/feature.md`](./analysis/feature.md) or a Phase in [`analysis/roadmap.md`](./analysis/roadmap.md).
   - Every PR must pass the rules in [`analysis/rules.md`](./analysis/rules.md) (no `.unwrap()`/`.expect()` in production crates, no unvetted dependencies, no dead code, no leaked secrets).
   - Untrusted fork PRs (when public) must run with **read-only** `GITHUB_TOKEN` permissions and must never receive signing keys or write-capable cache tokens.
3. **Secret & Supply-Chain Hygiene:**
   - Enable GitHub Secret Scanning and Push Protection.
   - Never commit `.env`, `credentials.toml`, registry tokens, or private signing keys.
   - Pin third-party GitHub Actions to **full commit SHAs** (not mutable `@v4` tags) in `.github/workflows/*.yml`.
   - Set minimal top-level `permissions: { contents: read }` in every workflow, elevating specific job permissions (e.g., `contents: write` or `id-token: write`) only on tagged release jobs.
4. **AI Agent GitHub Rules:**
   - Agents must never merge PRs, push tags, change repository visibility (`private` -> `public`), or alter branch protection rules without explicit user instruction.
   - Agents must never fabricate CI results or skip required local checks (`fmt`, `clippy`, `nextest`, `deny`) prior to pushing.

---

## 3. GitHub Actions CI Pipeline (`.github/workflows/ci.yml`)

### Trigger
- `pull_request` targeting `main`
- `push` targeting `main`
- `schedule` (nightly security/Miri/fuzz job)

### 5-Target Verification Matrix

| Job / Target | Runner | Checks Executed |
| :--- | :--- | :--- |
| **Format & Policy** | `ubuntu-latest` | `cargo fmt --all --check`, `cargo deny check`, `cargo audit` |
| **Linux x86_64** | `ubuntu-latest` | `cargo clippy --workspace --all-targets -- -D warnings`, `cargo nextest run --workspace`, `cargo test --workspace --doc` |
| **Linux ARM64** | `ubuntu-24.04-arm` | `cargo clippy --workspace --all-targets -- -D warnings`, `cargo nextest run --workspace` |
| **Windows x86_64** | `windows-latest` | `cargo clippy --workspace --all-targets -- -D warnings`, `cargo nextest run --workspace` |
| **macOS ARM64** | `macos-14` | `cargo clippy --workspace --all-targets -- -D warnings`, `cargo nextest run --workspace` |
| **macOS x86_64** | `macos-15-intel` *(or available Intel runner)* | `cargo clippy --workspace --all-targets -- -D warnings`, `cargo nextest run --workspace` |

### Nightly Verification Jobs
- **Miri UB Check (`ubuntu-latest`):** `cargo +nightly miri nextest run -p wolfrs-store -p wolfrs-security`
- **Fuzzing (`ubuntu-latest`):** `cargo fuzz run fuzz_crate_extract -- -max_total_time=120`
- **Benchmark Smoke:** Criterion compilation & baseline regression check in `benches/`.

---

## 4. GitHub Actions Release Build Pipeline (`.github/workflows/release.yml`)

### Release Trigger
- Signed/annotated semantic version tags matching `v*.*.*` (e.g., `v0.1.0-alpha`, `v0.5.0-beta`, `v1.0.0`).
- **Pre-Release Gate:** A tag may only be created on a `main` commit whose full CI matrix, `cargo deny check`, `cargo audit`, and release-candidate smoke suite are green.

### Release Build Matrix (5 Primary Targets)

| Target Triple | Runner | Build Command & Reproducibility | Archive Format |
| :--- | :--- | :--- | :--- |
| `x86_64-unknown-linux-gnu` | `ubuntu-latest` | `cargo build --release --locked --target x86_64-unknown-linux-gnu` | `.tar.xz` |
| `aarch64-unknown-linux-gnu` | `ubuntu-24.04-arm` | `cargo build --release --locked --target aarch64-unknown-linux-gnu` | `.tar.xz` |
| `x86_64-pc-windows-msvc` | `windows-latest` | `cargo build --release --locked --target x86_64-pc-windows-msvc` | `.zip` |
| `aarch64-apple-darwin` | `macos-14` | `cargo build --release --locked --target aarch64-apple-darwin` | `.tar.xz` |
| `x86_64-apple-darwin` | `macos-15-intel` | `cargo build --release --locked --target x86_64-apple-darwin` | `.tar.xz` |

### Release Build Standards
1. **Reproducible Compilation Environment:**
   - Pin Rust toolchain via `rust-toolchain.toml`.
   - Export `SOURCE_DATE_EPOCH` from the git tag commit timestamp (`git show -s --format=%ct HEAD`).
   - Strip host-specific filesystem paths via `RUSTFLAGS="--remap-path-prefix=$GITHUB_WORKSPACE=/build/wolfrs"`.
   - Always pass `--locked` and verify `Cargo.lock` integrity.
2. **Packaging Contents:**
   - Binary (`wolfrs` / `wolfrs.exe`), `README.md`, `LICENSE-MIT`, `LICENSE-APACHE`.
   - Never bundle `wolf` alias automatically inside release archives (`TD-008`).
3. **Checksums & Cryptographic Signing:**
   - Collect all 5 archives in a dedicated `publish` job (`permissions: { contents: write, id-token: write }`).
   - Generate `SHA256SUMS` covering all release archives.
   - Sign `SHA256SUMS` and archives using **OIDC keyless Sigstore Cosign** (and/or repository Minisign signing key stored in protected GitHub Release Environment) so `wolfrs self update` can cryptographically verify downloads before replacing binaries.
4. **Release Publication:**
   - Create GitHub Release with generated release notes, marking `*-alpha` / `*-beta` tags as `prerelease: true`.
   - Attach all 5 archives, `SHA256SUMS`, and `.sig`/`.bundle` provenance files.

---

## 5. Related Documents

- [`README.md`](./README.md) — Project overview and documentation map
- [`analysis/rules.md`](./analysis/rules.md) — Mandatory Rust coding and security rules
- [`analysis/ci-cd.md`](./analysis/ci-cd.md) — Detailed CI verification specification
- [`analysis/release-engineering.md`](./analysis/release-engineering.md) — Reproducible builds and `self update`
- [`analysis/contribution-guide.md`](./analysis/contribution-guide.md) — PR workflow and commit standards
