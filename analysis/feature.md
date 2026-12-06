# WOLFRS Product Feature & CLI Specification

> **Document Status:** Authoritative Product & Command Specification  
> **Project:** WOLFRS (`wolfrs`)  
> **Aligned Architecture:** 12-Crate Workspace (`wolfrs-cli`, `wolfrs-core`, `wolfrs-config`, `wolfrs-manifest`, `wolfrs-registry`, `wolfrs-resolver`, `wolfrs-download`, `wolfrs-store`, `wolfrs-security`, `wolfrs-build`, `wolfrs-cache`, `wolfrs-diagnostics`)  
> **Priority Legend:**
> - `P0` — Essential (Required for MVP / core package manager viability)
> - `P1` — Important (Required for Beta / unified DX & WolfPilot value proposition)
> - `P2` — Advanced (Required for Stable v1.0 / enterprise security, native caching, diagnostics)
> - `P3` — Future Research (Post-v1.0 / distributed builds, experimental sandboxing)  
> **Origin Tags:** `[Cargo Parity]` | `[Ecosystem Integration]` | `[WOLFRS Innovation]`

---

## Part I — Comprehensive Command-Line Design

### Global Flags & Exit Codes

**Global Flags (Available on all commands):**
- `-h, --help`: Print command help and exit `0`.
- `-V, --version`: Print `wolfrs` version, commit hash, and host triple.
- `-v, --verbose` / `-q, --quiet`: Adjust diagnostic verbosity.
- `--color <auto|always|never>`: Control ANSI color output.
- `--message-format <human|json>`: Select human terminal rendering or NDJSON structured events.
- `--manifest-path <PATH>`: Path to `Cargo.toml`.
- `--locked` / `--frozen` / `--offline`: Enforce lockfile immutability / disable network access.
- `--config <KEY=VALUE>`: Inline configuration override (Cargo-compatible precedence).
- `--profile-resource <fast|balanced|low-resource>`: Override `WolfPilot` scheduling profile.
- `--trust-policy <default|trusted|strict|custom>`: Override `wolfrs-security` policy.

**Standard Exit Codes:**
- `0`: Success.
- `1`: General / operational failure (or test/lint/audit failure).
- `2`: CLI argument / usage / configuration syntax error.
- `3`: Dependency resolution failure (conflict, missing version, MSRV mismatch).
- `4`: Network / registry / transport failure.
- `5`: Integrity / security / trust-policy violation.
- `6`: Compilation / linker / build script failure.

---

### Complete Command Specification (30 Commands)

#### 1. `wolfrs init`
- **Purpose:** Initialize a Rust package in an existing directory (`[Cargo Parity]`).
- **Syntax:** `wolfrs init [OPTIONS] [PATH]`
- **Arguments & Flags:** `[PATH]` (default `.`); `--bin` / `--lib`, `--name <NAME>`, `--edition <2021|2024>`, `--vcs <git|none>`.
- **Expected Output:** Creates `Cargo.toml` and `src/main.rs` or `src/lib.rs`; prints created package summary.
- **Exit Codes:** `0`, `1` (I/O error), `2` (invalid args/existing manifest conflict).
- **Cargo Compatibility:** Full parity with `cargo init` flags and default Edition handling.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-manifest` -> `wolfrs-diagnostics`.
- **Error Behavior:** Refuses to overwrite existing `Cargo.toml` or colliding `src/`; suggests `wolfrs doctor` or manual cleanup.

#### 2. `wolfrs new`
- **Purpose:** Create a new Rust package in a new directory (`[Cargo Parity]`).
- **Syntax:** `wolfrs new [OPTIONS] <PATH>`
- **Arguments & Flags:** `<PATH>`; `--bin` / `--lib`, `--name <NAME>`, `--edition <2021|2024>`, `--vcs <git|none>`.
- **Expected Output:** Creates directory, initializes VCS (if `--vcs git`), generates `Cargo.toml` and starter source.
- **Exit Codes:** `0`, `1`, `2`.
- **Cargo Compatibility:** Full parity with `cargo new`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-manifest`.
- **Error Behavior:** Fails atomically if `<PATH>` already exists; rolls back partial directory creation on write failure.

#### 3. `wolfrs add`
- **Purpose:** Add dependencies to `Cargo.toml`, resolve/update `Cargo.lock`, verify security policy, and prefetch into `wolfrs-store` (`[Cargo Parity]` + `[WOLFRS Innovation]`).
- **Syntax:** `wolfrs add [OPTIONS] <DEP_SPEC>...`
- **Arguments & Flags:** `<DEP_SPEC>` (`serde`, `tokio@1.40`, `foo --git ...`); `--dev`, `--build`, `--target <TRIPLE>`, `--features <F>`, `--no-default-features`, `--optional`, `--rename <ALIAS>`, `--path <DIR>`, `--git <URL>`, `--rev/--tag/--branch`, `--dry-run`, `--trust`.
- **Expected Output:** Displays resolved version, feature summary, security notice if dependency introduces `build.rs`/`proc-macro` or RustSec advisory, and updates `Cargo.toml` + `Cargo.lock` preserving comments/formatting.
- **Exit Codes:** `0`, `2`, `3`, `4`, `5`.
- **Cargo Compatibility:** Compatible with `cargo add` CLI flags and `toml_edit` lossless editing; adds security preflight notice.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-manifest` -> `wolfrs-resolver` -> `wolfrs-registry` -> `wolfrs-security` -> `wolfrs-download` -> `wolfrs-store`.
- **Error Behavior:** Leaves `Cargo.toml` and `Cargo.lock` untouched on resolution, network, or `Strict` policy failure.

#### 4. `wolfrs remove`
- **Purpose:** Remove dependencies from `Cargo.toml` and prune unused lockfile entries (`[Cargo Parity]`).
- **Syntax:** `wolfrs remove [OPTIONS] <DEP>...`
- **Arguments & Flags:** `<DEP>...`; `--dev`, `--build`, `--target <TRIPLE>`, `-p, --package <SPEC>`, `--dry-run`.
- **Expected Output:** Lists removed dependencies and updates `Cargo.toml` + `Cargo.lock` losslessly.
- **Exit Codes:** `0`, `2`.
- **Cargo Compatibility:** Full parity with `cargo remove`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-manifest` -> `wolfrs-resolver`.
- **Error Behavior:** Errors cleanly if dependency does not exist in target section, listing sections where it *is* present.

#### 5. `wolfrs install`
- **Purpose:** Dual-mode command: (a) **Project mode** (when run in a workspace without `<CRATE>` or with `--project`): resolve, verify, and hydrate all project dependencies into `wolfrs-store` and Cargo-compatible source cache without compiling; (b) **Binary mode** (when `<CRATE>` or `--path`/`--git` is supplied): compile and install Rust binary executables globally (`[Cargo Parity]` + `[WOLFRS Innovation]`).
- **Syntax:** `wolfrs install [OPTIONS] [CRATE]...`
- **Arguments & Flags:** `[CRATE]...`; `--version <REQ>`, `--path <PATH>`, `--git <URL>`, `--root <DIR>`, `--force`, `--locked`, `--project` (explicit project dependency hydration, Bun-inspired).
- **Expected Output:** Progress bar for parallel downloads/extractions or binary install path summary.
- **Exit Codes:** `0`, `3`, `4`, `5`, `6`.
- **Cargo Compatibility:** `wolfrs install <crate>` matches `cargo install`; zero-arg `wolfrs install` hydrates workspace deps (distinct from `cargo install --path .`—documented clearly to avoid ambiguity; `--path .` triggers binary install).
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-resolver` -> `wolfrs-download` -> `wolfrs-store` -> `wolfrs-build`.
- **Error Behavior:** Refuses binary overwrite unless `--force`; rejects untrusted binaries under `Strict` policy.

#### 6. `wolfrs uninstall`
- **Purpose:** Uninstall a previously installed global Rust binary (`[Cargo Parity]`).
- **Syntax:** `wolfrs uninstall [OPTIONS] <SPEC>...`
- **Arguments & Flags:** `<SPEC>...`; `-p, --package <SPEC>`, `--bin <NAME>`, `--root <DIR>`.
- **Expected Output:** Lists removed binaries and updates `.crates.toml` / `.crates2.json` tracking metadata.
- **Exit Codes:** `0`, `1`, `2`.
- **Cargo Compatibility:** Parity with `cargo uninstall`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-store` -> `wolfrs-manifest`.
- **Error Behavior:** Clear error if binary is not tracked in target root.

#### 7. `wolfrs update`
- **Purpose:** Update dependencies recorded in `Cargo.lock` (`[Cargo Parity]`).
- **Syntax:** `wolfrs update [OPTIONS] [SPEC]...`
- **Arguments & Flags:** `[SPEC]...`; `--precise <VER>`, `--aggressive`, `--recursive`, `--dry-run`, `--breaking`.
- **Expected Output:** Diff table showing `old -> new` versions (plus any new advisories or `build.rs` introductions).
- **Exit Codes:** `0`, `3`, `4`, `5`.
- **Cargo Compatibility:** Full parity with `cargo update`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-manifest` -> `wolfrs-resolver` -> `wolfrs-registry` -> `wolfrs-security`.
- **Error Behavior:** Never mutates `Cargo.lock` on failure or `--dry-run`.

#### 8. `wolfrs build`
- **Purpose:** Compile local packages and dependencies (`[Cargo Parity]` + `[WOLFRS Innovation]`).
- **Syntax:** `wolfrs build [OPTIONS]`
- **Arguments & Flags:** `-p, --package <SPEC>`, `--workspace`, `--exclude <SPEC>`, `--release`, `--profile <NAME>`, `--target <TRIPLE>`, `--bin/--lib/--examples/--tests/--benches/--all-targets`, `--features`, `--all-features`, `--no-default-features`, `-j, --jobs <N>`, `--timings`, `--keep-going`.
- **Expected Output:** Compiler diagnostics, progress with live `WolfPilot` profile indicator, artifact summary.
- **Exit Codes:** `0`, `3`, `5`, `6`.
- **Cargo Compatibility:** Full CLI flag parity with `cargo build`; executes via Stage 1/2/3 backend.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-resolver` -> `wolfrs-store` -> `wolfrs-security` -> `wolfrs-build` -> `wolfrs-cache`.
- **Error Behavior:** Propagates `rustc` diagnostics verbatim; prints `WolfPilot` OOM/sandbox diagnostics if a build unit is blocked or throttled.

#### 9. `wolfrs check`
- **Purpose:** Type-check and borrow-check targets without final machine-code emission (`[Cargo Parity]`).
- **Syntax:** `wolfrs check [OPTIONS]`
- **Arguments & Flags:** Mirrors `wolfrs build` target/feature/workspace flags.
- **Expected Output:** `rustc` metadata/check diagnostics.
- **Exit Codes:** `0`, `5`, `6`.
- **Cargo Compatibility:** Full parity with `cargo check`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-build` -> `wolfrs-cache`.
- **Error Behavior:** Respects `--trust-policy` because `check` still compiles and runs `build.rs` and `proc-macro`s!

#### 10. `wolfrs run`
- **Purpose:** Build and execute a binary or example target (`[Cargo Parity]`).
- **Syntax:** `wolfrs run [OPTIONS] [-- <ARGS>...]`
- **Arguments & Flags:** `--bin <NAME>`, `--example <NAME>`, `-p, --package`, build/profile flags, `-- <ARGS>...`.
- **Expected Output:** Build output followed by target stdout/stderr.
- **Exit Codes:** Mirrors child process exit code on execution, or `1–6` on build/resolve failure.
- **Cargo Compatibility:** Full parity with `cargo run`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-build`.
- **Error Behavior:** Prompts/errors clearly when multiple binaries exist without `--bin` or `default-run`.

#### 11. `wolfrs test`
- **Purpose:** Compile and execute unit, integration, and doc tests, with optional process-per-test runner (`[Cargo Parity]` + `[Ecosystem Integration]`).
- **Syntax:** `wolfrs test [OPTIONS] [TESTNAME] [-- <ARGS>...]`
- **Arguments & Flags:** Standard `cargo test` flags (`--doc`, `--no-run`, `--no-fail-fast`), plus `--runner <cargo|nextest>` (auto-delegating to `cargo-nextest` if selected/detected for non-doctests).
- **Expected Output:** Structured pass/fail/ignored summary and failing test output.
- **Exit Codes:** `0`, `1` (test failure), `5`, `6`.
- **Cargo Compatibility:** Full `cargo test` flag compatibility.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-build` -> `wolfrs-diagnostics`.
- **Error Behavior:** Distinguishes compile failure (`6`) from test assertion failure (`1`).

#### 12. `wolfrs bench`
- **Purpose:** Compile and run benchmarks (`[Cargo Parity]`).
- **Syntax:** `wolfrs bench [OPTIONS] [BENCHNAME] [-- <ARGS>...]`
- **Arguments & Flags:** Mirrors `cargo bench` (`--no-run`, `--bench <NAME>`, `--workspace`, `-- <ARGS>...`).
- **Expected Output:** Benchmark execution output (Criterion / standard harness).
- **Exit Codes:** `0`, `1`, `6`.
- **Cargo Compatibility:** Full parity with `cargo bench`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-build`.
- **Error Behavior:** Reports missing benchmark targets clearly.

#### 13. `wolfrs clean`
- **Purpose:** Remove project target/build artifacts (`[Cargo Parity]`).
- **Syntax:** `wolfrs clean [OPTIONS]`
- **Arguments & Flags:** `-p, --package <SPEC>`, `--release`, `--profile <NAME>`, `--target <TRIPLE>`, `--doc`, `--dry-run`. *(Note: does NOT wipe global `wolfrs-store`; use `wolfrs cache clean` for global stores.)*
- **Expected Output:** Number of files and bytes removed (or would remove under `--dry-run`).
- **Exit Codes:** `0`, `1`, `2`.
- **Cargo Compatibility:** Parity with `cargo clean`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-build` -> `wolfrs-cache`.
- **Error Behavior:** Warns if files are locked by running processes (e.g., `rust-analyzer` on Windows).

#### 14. `wolfrs fix`
- **Purpose:** Automatically apply compiler-suggested lint/edition fixes (`[Cargo Parity]`).
- **Syntax:** `wolfrs fix [OPTIONS]`
- **Arguments & Flags:** `--edition`, `--edition-idioms`, `--broken-code`, `--allow-dirty`, `--allow-staged`, `--allow-no-vcs`, workspace/target flags.
- **Expected Output:** List of patched files and applied diagnostics.
- **Exit Codes:** `0`, `1`, `6`.
- **Cargo Compatibility:** Full parity with `cargo fix`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-build`.
- **Error Behavior:** Refuses dirty git working trees unless `--allow-dirty` is passed.

#### 15. `wolfrs fmt`
- **Purpose:** Format workspace Rust sources via `rustfmt` (`[Ecosystem Integration]`).
- **Syntax:** `wolfrs fmt [OPTIONS] [-- <RUSTFMT_ARGS>...]`
- **Arguments & Flags:** `--check`, `-p, --package <SPEC>`, `--all`, `-- <RUSTFMT_ARGS>...`.
- **Expected Output:** Diffs (under `--check`) or formatted confirmation.
- **Exit Codes:** `0`, `1` (`--check` diff or `rustfmt` error), `2`.
- **Cargo Compatibility:** Parity with `cargo fmt`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-build` -> `wolfrs-diagnostics`.
- **Error Behavior:** Checks `rustfmt` availability; recommends `rustup component add rustfmt` if missing.

#### 16. `wolfrs clippy`
- **Purpose:** Run `clippy-driver` lints across workspace targets (`[Ecosystem Integration]`).
- **Syntax:** `wolfrs clippy [OPTIONS] [-- <CLIPPY_ARGS>...]`
- **Arguments & Flags:** Standard build/target/workspace flags + `--fix`, `--no-deps`, `-- <CLIPPY_ARGS>...`.
- **Expected Output:** Clippy lint warnings/errors with fix suggestions.
- **Exit Codes:** `0`, `1` (warnings with `-D warnings`), `6`.
- **Cargo Compatibility:** Parity with `cargo clippy`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-build`.
- **Error Behavior:** Respects trust policy; reports missing `clippy` component cleanly.

#### 17. `wolfrs doc`
- **Purpose:** Generate HTML documentation via `rustdoc` (`[Cargo Parity]`).
- **Syntax:** `wolfrs doc [OPTIONS]`
- **Arguments & Flags:** `--open`, `--no-deps`, `--document-private-items`, `-p, --package`, `--workspace`, `--target`.
- **Expected Output:** Path to `target/doc/<crate>/index.html`.
- **Exit Codes:** `0`, `6`.
- **Cargo Compatibility:** Full parity with `cargo doc`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-build`.
- **Error Behavior:** Fails cleanly on broken intra-doc links if configured via `RUSTDOCFLAGS`.

#### 18. `wolfrs tree`
- **Purpose:** Display resolved dependency graph with features, duplicates, and security flags (`[Cargo Parity]` + `[WOLFRS Innovation]`).
- **Syntax:** `wolfrs tree [OPTIONS]`
- **Arguments & Flags:** `-p, --package`, `-i, --invert <SPEC>`, `-d, --duplicates`, `-e, --edges <normal|build|dev|features|all>`, `--depth <N>`, `--prefix <indent|depth|none>`, `--target <TRIPLE|all>`.
- **Expected Output:** ASCII/Unicode dependency tree (or JSON under `--message-format=json`).
- **Exit Codes:** `0`, `3`.
- **Cargo Compatibility:** Parity with `cargo tree` flags; optionally annotates crates with `build.rs` / `proc-macro` / RustSec advisory badges.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-resolver` -> `wolfrs-diagnostics`.
- **Error Behavior:** Handles cyclic dev-dependency edges safely without infinite recursion.

#### 19. `wolfrs search`
- **Purpose:** Search packages in `crates.io` or configured registry (`[Cargo Parity]`).
- **Syntax:** `wolfrs search [OPTIONS] <QUERY>...`
- **Arguments & Flags:** `<QUERY>...`, `--limit <N>`, `--registry <NAME>`, `--index <URL>`.
- **Expected Output:** Table of crate name, latest version, description, downloads.
- **Exit Codes:** `0`, `4`.
- **Cargo Compatibility:** Parity with `cargo search`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-registry`.
- **Error Behavior:** Fails with actionable hint under `--offline`.

#### 20. `wolfrs info`
- **Purpose:** Display detailed package metadata from registry and local cache (`[Cargo Parity]` + `[WOLFRS Innovation]`).
- **Syntax:** `wolfrs info [OPTIONS] <SPEC>`
- **Arguments & Flags:** `<SPEC>` (`serde` or `serde@1.0.210`), `--registry <NAME>`, `--index <URL>`.
- **Expected Output:** Version, license, MSRV (`rust-version`), repository, features, dependencies, owners, `build.rs`/`proc-macro` indicator, RustSec advisory status.
- **Exit Codes:** `0`, `3`, `4`.
- **Cargo Compatibility:** Parity with stabilized `cargo info` plus security metadata enrichment.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-registry` -> `wolfrs-security` -> `wolfrs-diagnostics`.
- **Error Behavior:** Uses local sparse index cache if `--offline` and cached.

#### 21. `wolfrs publish`
- **Purpose:** Package and upload a crate to a registry (`[Cargo Parity]`).
- **Syntax:** `wolfrs publish [OPTIONS]`
- **Arguments & Flags:** `--dry-run`, `--no-verify`, `--allow-dirty`, `--registry <NAME>`, `--token <TOKEN>`, `-p, --package <SPEC>`, `--all-features`, `--features`.
- **Expected Output:** Verification build summary, tarball size, upload status.
- **Exit Codes:** `0`, `2`, `4`, `5`, `6`.
- **Cargo Compatibility:** Full parity with `cargo publish` (including workspace publish ordering and credential providers).
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-manifest` -> `wolfrs-build` -> `wolfrs-registry` -> `wolfrs-security`.
- **Error Behavior:** Never leaks registry bearer tokens in logs or JSON output; warns on missing license/repository.

#### 22. `wolfrs package`
- **Purpose:** Assemble local crate into a verified `.crate` tarball (`[Cargo Parity]`).
- **Syntax:** `wolfrs package [OPTIONS]`
- **Arguments & Flags:** `--list`, `--no-verify`, `--allow-dirty`, `-p, --package <SPEC>`.
- **Expected Output:** List of packaged files or generated `.crate` archive path + SHA-256 digest.
- **Exit Codes:** `0`, `2`, `6`.
- **Cargo Compatibility:** Full parity with `cargo package`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-manifest` -> `wolfrs-store` -> `wolfrs-build`.
- **Error Behavior:** Enforces dirty-git checks unless `--allow-dirty`.

#### 23. `wolfrs audit`
- **Purpose:** Built-in vulnerability, license, yanked-crate, and policy audit (`[Ecosystem Integration]` + `[WOLFRS Innovation]`).
- **Syntax:** `wolfrs audit [OPTIONS]`
- **Arguments & Flags:** `--db <PATH>`, `--no-fetch`, `--deny <warnings|advisories|yanked|unmaintained|unsound|licenses>`, `--ignore <ID>`, `--fix` (suggests safe lockfile bumps), `--check-build-scripts`.
- **Expected Output:** Severity-ranked findings table (RustSec IDs, license violations, untrusted `build.rs`/`proc-macro` crates).
- **Exit Codes:** `0` (clean), `1` / `5` (violations found), `4` (advisory DB fetch failure).
- **Cargo Compatibility:** Replaces separate `cargo audit` + `cargo deny` invocations for standard checks while reading `Cargo.lock`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-manifest` -> `wolfrs-security` -> `wolfrs-diagnostics`.
- **Error Behavior:** Fails closed in CI when `--no-fetch` lacks a cached advisory DB.

#### 24. `wolfrs metadata`
- **Purpose:** Emit machine-readable JSON describing workspace members and resolved dependency graph (`[Cargo Parity]`).
- **Syntax:** `wolfrs metadata [OPTIONS]`
- **Arguments & Flags:** `--format-version 1`, `--no-deps`, `--filter-platform <TRIPLE>`, `--features`, `--all-features`, `--no-default-features`.
- **Expected Output:** JSON schema compatible with `cargo metadata --format-version 1` (so tools like `rust-analyzer` work seamlessly).
- **Exit Codes:** `0`, `3`.
- **Cargo Compatibility:** Strict schema parity with `cargo metadata --format-version 1`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-manifest` -> `wolfrs-resolver`.
- **Error Behavior:** Outputs structured error JSON to stderr on resolution failure.

#### 25. `wolfrs config`
- **Purpose:** Inspect effective merged configuration and provenance (`[Cargo Parity]` + `[WOLFRS Innovation]`).
- **Syntax:** `wolfrs config <get|list|set|unset> [OPTIONS]`
- **Arguments & Flags:** `get <KEY>`, `list`, `set <KEY> <VAL> [--global]`, `--format <toml|json>`, `--show-origin`.
- **Expected Output:** Merged configuration values annotated with source file/env precedence.
- **Exit Codes:** `0`, `2`.
- **Cargo Compatibility:** Superset of `cargo -Z unstable-options config get` (stabilized in WOLFRS).
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-config`.
- **Error Behavior:** Redacts credential tokens automatically unless explicitly authorized.

#### 26. `wolfrs cache`
- **Purpose:** Inspect, verify integrity, and garbage-collect global package store, sparse index cache, and build artifact cache (`[WOLFRS Innovation]`).
- **Syntax:** `wolfrs cache <info|gc|verify|clean> [OPTIONS]`
- **Arguments & Flags:** `--max-age <DAYS>`, `--max-size <SIZE>`, `--dry-run`, `--store-only`, `--artifacts-only`.
- **Expected Output:** Disk breakdown by store/index/artifacts, orphan blobs reclaimed, BLAKE3 integrity verification report.
- **Exit Codes:** `0`, `1`, `5` (corruption detected during `verify`).
- **Cargo Compatibility:** Extends Cargo beyond `cargo clean` (which only cleans local `target/`).
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-store` -> `wolfrs-cache` -> `wolfrs-diagnostics`.
- **Error Behavior:** Acquires store advisory locks; skips in-use leases safely.

#### 27. `wolfrs analyze`
- **Purpose:** Profile build graph critical path, `proc-macro` chokepoints, memory peaks, and cache hit/miss reasons (`[WOLFRS Innovation]`).
- **Syntax:** `wolfrs analyze [OPTIONS]`
- **Arguments & Flags:** `--last-build`, `--timings-html <PATH>`, `--critical-path`, `--memory`.
- **Expected Output:** Ranked bottleneck report (top slow units, peak RSS units, `sccache`/`wolfrs-cache` miss reasons, linker share of build time).
- **Exit Codes:** `0`, `1`.
- **Cargo Compatibility:** Superset of `cargo build --timings`.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-build` -> `wolfrs-cache` -> `wolfrs-diagnostics`.
- **Error Behavior:** Gracefully reports if no build telemetry is recorded yet.

#### 28. `wolfrs doctor`
- **Purpose:** Diagnose toolchain, linker (`rust-lld`/`mold`/`wild`), TLS certificates, disk filesystem capabilities (hardlink/CoW), OS sandbox availability, and cache health (`[WOLFRS Innovation]`).
- **Syntax:** `wolfrs doctor [OPTIONS]`
- **Arguments & Flags:** `--fix` (non-destructive remediation suggestions/cache index repair), `--json`.
- **Expected Output:** Checklist of PASS / WARN / FAIL diagnostics across toolchain, network, filesystem, and security layers.
- **Exit Codes:** `0` (healthy), `1` (critical issue detected).
- **Cargo Compatibility:** No Cargo built-in equivalent.
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-diagnostics` -> all core subsystems.
- **Error Behavior:** Never fails abruptly; collects all checks before reporting.

#### 29. `wolfrs self update`
- **Purpose:** Update (or inspect/manage alias for) the `wolfrs` binary itself (`[WOLFRS Innovation]`).
- **Syntax:** `wolfrs self <update|check|install-alias|uninstall-alias> [OPTIONS]`
- **Arguments & Flags:** `--version <TAG>`, `--check`, `--no-verify` (forbidden in `Strict` mode).
- **Expected Output:** Current vs. latest release, SHA-256 + signature verification status, atomic binary swap.
- **Exit Codes:** `0`, `4`, `5`.
- **Cargo Compatibility:** Analogous to `rustup self update` (not `cargo`).
- **Crate Responsibility:** `wolfrs-cli` -> `wolfrs-download` -> `wolfrs-security`.
- **Error Behavior:** Verifies cryptographic release signature & SHA-256 before replacing executable; handles Windows running-binary rename-swap cleanly.

#### 30. `wolfrs help`
- **Purpose:** Display command reference, examples, and configuration guides (`[Cargo Parity]`).
- **Syntax:** `wolfrs help [SUBCOMMAND]`
- **Exit Codes:** `0`, `2`.
- **Crate Responsibility:** `wolfrs-cli`.

---

## Part II — Subsystem Feature Specifications (27 Categories)

*Each feature below specifies ID, Name, Origin, Priority, Release Target, Description, User Benefit, Technical Behavior, Implementation Requirements (Crates), Dependencies, Security/Performance Implications, Edge Cases, Testing Requirements, and Acceptance Criteria.*

### 1. CLI and Developer Experience

- **`FEAT-CLI-001` — Unified Clap CLI & Help System** `[Cargo Parity]` | **P0** | **MVP**
  - **Description:** Single `wolfrs` binary exposing cohesive subcommands, shell completions (`bash`, `zsh`, `fish`, `powershell`), and consistent global flags.
  - **User Benefit:** Eliminates memorizing disparate third-party `cargo-*` plugin flags.
  - **Technical Behavior:** Uses `clap` derive/builder with lazy subcommand initialization so startup overhead stays minimal.
  - **Implementation Requirements:** `wolfrs-cli`, `clap`.
  - **Dependencies:** `wolfrs-core`.
  - **Security/Perf:** Avoid network or heavy disk reads during `--help` / `--version`; sanitize echoed args.
  - **Edge Cases:** Pass-through `--` arguments to `run`, `test`, `fmt`, `clippy`.
  - **Testing:** CLI snapshot tests (`trycmd` / integration tests) across Windows/Linux/macOS.
  - **Acceptance Criteria:** All MVP subcommands parse cleanly; `--help` completes in <20 ms cold.

- **`FEAT-CLI-002` — Structured JSON Event Stream (`--message-format=json`)** `[Cargo Parity]` | **P1** | **Beta**
  - **Description:** Machine-readable NDJSON output for resolution, downloads, audit findings, and build progress.
  - **User Benefit:** Enables clean IDE, editor, and CI integration.
  - **Technical Behavior:** Emits versioned JSON lines (`schema_version: 1`) on stdout while keeping human prose off stdout.
  - **Implementation Requirements:** `wolfrs-diagnostics`, `serde_json`.
  - **Dependencies:** `FEAT-CLI-001`.
  - **Security/Perf:** Redact secrets/tokens before serialization; buffered stdout writer.
  - **Edge Cases:** Broken pipe (`SIGPIPE` / `BrokenPipe`) exits cleanly without panic.
  - **Testing:** JSON schema validation tests in `tests/integration/`.
  - **Acceptance Criteria:** Every JSON message validates against documented schema.

- **`FEAT-CLI-003` — Optional `wolf` Short Alias Installer** `[WOLFRS Innovation]` | **P2** | **v1.0**
  - **Description:** Opt-in `wolfrs self install-alias` creating a `wolf` symlink/shim without colliding by default.
  - **User Benefit:** Fast typing ergonomics for users who want Bun-like brevity without breaking existing `wolf` scripts.
  - **Technical Behavior:** Checks PATH for existing `wolf` executable; refuses overwrite unless `--force`.
  - **Implementation Requirements:** `wolfrs-cli`.
  - **Dependencies:** `FEAT-SELF-001`.
  - **Security/Perf:** Never modify system-wide `/usr/bin` without user permissions.
  - **Edge Cases:** Windows symlink privilege vs `.cmd`/hardlink shim.
  - **Testing:** Integration test in isolated temp `PATH`.
  - **Acceptance Criteria:** Collision check prevents silent shadowing; uninstall cleanly removes alias.

### 2. Project Management

- **`FEAT-PROJ-001` — Package Initialization (`init` / `new`)** `[Cargo Parity]` | **P0** | **MVP**
  - **Description:** Create binary or library crates with Edition 2021/2024 templates and optional Git init.
  - **User Benefit:** Instant project scaffolding compatible with Cargo and `rust-analyzer`.
  - **Technical Behavior:** Validates package identifier rules against `crates.io` naming rules before writing files.
  - **Implementation Requirements:** `wolfrs-manifest`, `wolfrs-cli`.
  - **Dependencies:** `FEAT-CLI-001`.
  - **Security/Perf:** Rejects reserved Windows filenames and invalid crate characters.
  - **Edge Cases:** Existing `.git` directory, nested workspace auto-detection (`[workspace.members]` hint).
  - **Testing:** Integration tests verifying `cargo check` succeeds on generated templates.
  - **Acceptance Criteria:** Generated projects pass both `wolfrs check` and `cargo check`.

- **`FEAT-PROJ-002` — Workspace-Aware Template & `wolfrs.toml` Scaffolding** `[WOLFRS Innovation]` | **P1** | **Beta**
  - **Description:** Automatically detect parent workspace and optionally scaffold `.wolfrs/config.toml` security/resource defaults.
  - **User Benefit:** Consistent team defaults for trust policy and `WolfPilot`.
  - **Technical Behavior:** Walks upward for workspace `Cargo.toml`; registers member cleanly when requested.
  - **Implementation Requirements:** `wolfrs-manifest`, `wolfrs-config`.
  - **Dependencies:** `FEAT-PROJ-001`, `FEAT-WS-001`.
  - **Security/Perf:** No network access required.
  - **Edge Cases:** Excluded workspace subdirectories (`workspace.exclude`).
  - **Testing:** Workspace scaffolding integration tests.
  - **Acceptance Criteria:** Parent `Cargo.toml` edits preserve all existing comments/formatting.

### 3. Manifest Management

- **`FEAT-MAN-001` — Full `Cargo.toml` Schema Parser & Lossless Editor** `[Cargo Parity]` | **P0** | **MVP**
  - **Description:** Parse all stable `Cargo.toml` tables (`[package]`, dependencies, features, profiles, targets, workspace inheritance) and perform comment-preserving edits via `toml_edit`.
  - **User Benefit:** 100% compatibility with existing Rust repositories without mangling developer comments.
  - **Technical Behavior:** Separates typed read-only `Manifest` model from `toml_edit::DocumentMut` mutation passes.
  - **Implementation Requirements:** `wolfrs-manifest`, `toml_edit`, `semver`.
  - **Dependencies:** `wolfrs-core`.
  - **Security/Perf:** Enforce manifest size cap (e.g., 10 MiB) to avoid parser DoS.
  - **Edge Cases:** `workspace = true` inheritance, renamed dependencies (`package = "..."`), platform `cfg(...)` tables.
  - **Testing:** Property tests + corpus tests against top 100 open-source `Cargo.toml` files.
  - **Acceptance Criteria:** Round-trip edit diffs touch only intended dependency keys.

- **`FEAT-MAN-002` — Multi-Target & Feature Validation Diagnostics** `[WOLFRS Innovation]` | **P1** | **Beta**
  - **Description:** Static validation of feature references (`dep:foo`, `foo?/bar`), conflicting dependency keys, and MSRV (`rust-version`) mismatches at manifest load time.
  - **User Benefit:** Catches typos in `[features]` before hitting registry or compiler errors.
  - **Technical Behavior:** Validates weak dependency feature syntax and cyclic feature activations locally.
  - **Implementation Requirements:** `wolfrs-manifest`, `wolfrs-diagnostics`.
  - **Dependencies:** `FEAT-MAN-001`.
  - **Security/Perf:** O(features + deps) in-memory check (<5 ms).
  - **Edge Cases:** Optional dependencies implicitly creating features unless `dep:` syntax used.
  - **Testing:** Unit tests covering Cargo feature syntax edge cases.
  - **Acceptance Criteria:** Emits precise file/line span diagnostics on invalid feature specs.

### 4. Dependency Management

- **`FEAT-DEP-001` — `wolfrs add` / `remove` / `update`** `[Cargo Parity]` | **P0** | **MVP**
  - **Description:** Add, remove, and update registry, path, and Git dependencies with full feature/target flag support.
  - **User Benefit:** Familiar workflow with faster sparse-index fetching and built-in security warnings.
  - **Technical Behavior:** Resolves latest compatible version, writes `Cargo.toml` atomically, updates `Cargo.lock`, and stages crates in `wolfrs-store`.
  - **Implementation Requirements:** `wolfrs-manifest`, `wolfrs-resolver`, `wolfrs-registry`, `wolfrs-download`, `wolfrs-store`.
  - **Dependencies:** `FEAT-MAN-001`, `FEAT-RES-001`.
  - **Security/Perf:** Displays warning if newly added crate contains `build.rs` or `proc-macro = true` (blocked under `Strict` until trusted).
  - **Edge Cases:** Adding workspace-inherited deps (`workspace.dependencies`), `--precise` downgrades.
  - **Testing:** Compatibility tests against `cargo add`/`remove`/`update` lockfile outputs.
  - **Acceptance Criteria:** Atomic rollback if resolution or policy fails.

- **`FEAT-DEP-002` — Git & Path Dependency Support** `[Cargo Parity]` | **P1** | **Beta**
  - **Description:** Fetch Git repositories via pure-Rust `gitoxide` (`gix`) and resolve local `path` dependencies.
  - **User Benefit:** No `libgit2`/OpenSSL C build issues; clean workspace path linking.
  - **Technical Behavior:** Encodes `Cargo.lock` v3/v4 Git source URLs accurately (`git+<url>?branch=...#<rev>`).
  - **Implementation Requirements:** `wolfrs-registry`, `gix`.
  - **Dependencies:** `FEAT-MAN-001`.
  - **Security/Perf:** Shallow fetches where possible; `Strict` policy forbids unpinned Git deps without explicit `rev`.
  - **Edge Cases:** Submodules, SSH auth via credential helper, relative workspace paths.
  - **Testing:** Local bare Git repo fixture tests.
  - **Acceptance Criteria:** Generated `Cargo.lock` Git `source` strings match Cargo byte-for-byte.

### 5. Dependency Resolution

- **`FEAT-RES-001` — PubGrub CDCL Version & Cargo Feature Resolver (v2/v3 MSRV-Aware)** `[Cargo Parity]` + `[WOLFRS Innovation]` | **P0** | **MVP**
  - **Description:** Independent resolver combining `pubgrub` conflict-driven solving with exact Cargo Resolver v2/v3 feature unification and MSRV-aware fallback.
  - **User Benefit:** Fast resolution with clear conflict explanations when versions clash.
  - **Technical Behavior:** Isolates `pubgrub` (`MPL-2.0`) behind a clean internal solver trait; splits host (`build-dependencies`/`proc-macro`) vs. target vs. dev feature graphs; enforces single `links` uniqueness.
  - **Implementation Requirements:** `wolfrs-resolver`, `pubgrub`, `semver`, `petgraph`.
  - **Dependencies:** `FEAT-MAN-001`, `FEAT-REG-001`.
  - **Security/Perf:** Deterministic tie-breaking (highest compatible non-yanked version respecting `rust-version`).
  - **Edge Cases:** Yanked versions already pinned in `Cargo.lock` must remain valid unless `update` is invoked; cyclic `dev-dependencies` must be allowed.
  - **Testing:** Differential fuzz/property tests comparing `wolfrs-resolver` graphs against `cargo` on complex crates (`tokio`, `reqwest`, `axum`, `polars`).
  - **Acceptance Criteria:** Zero feature-leak bugs on `no_std` + `proc-macro` graphs; human-readable PubGrub error traces.

- **`FEAT-RES-002` — Speculative Concurrent Index Prefetching** `[WOLFRS Innovation]` | **P1** | **Beta**
  - **Description:** As PubGrub inspects candidate dependencies, asynchronously prefetch sparse index entries for newly discovered transitive crate names in bounded batches.
  - **User Benefit:** Cuts cold dependency resolution wall-clock latency by overlapping network RTTs with solver evaluation.
  - **Technical Behavior:** Background Tokio task pool fed by a deduplicated channel of uncached crate names, capped by `max_concurrent_index_fetches`.
  - **Implementation Requirements:** `wolfrs-resolver`, `wolfrs-registry`, `tokio`.
  - **Dependencies:** `FEAT-RES-001`, `FEAT-REG-001`.
  - **Security/Perf:** Bounded concurrency prevents HTTP 429 rate-limiting on registries.
  - **Edge Cases:** Cancellation on solver failure or early exit.
  - **Testing:** Mock HTTP latency-injection benchmark comparing sequential vs. speculative prefetch.
  - **Acceptance Criteria:** Cold index fetch count matches exact needed crates (zero speculative `.crate` tarball downloads).

### 6. Registry Integration

- **`FEAT-REG-001` — Sparse HTTP Registry Client (`crates.io` Default)** `[Cargo Parity]` | **P0** | **MVP**
  - **Description:** Full implementation of Cargo sparse registry protocol (`sparse+https://index.crates.io/`), `config.json` templates, and `ETag`/`If-None-Match` conditional caching.
  - **User Benefit:** Fast, low-bandwidth metadata lookups compatible with `crates.io` and modern private registries.
  - **Technical Behavior:** Normalizes `crates.io` sparse index URL to `registry+https://github.com/rust-lang/crates.io-index` in `Cargo.lock` for Cargo parity.
  - **Implementation Requirements:** `wolfrs-registry`, `reqwest`, `rusqlite`.
  - **Dependencies:** `FEAT-CFG-001`.
  - **Security/Perf:** HTTPS-only by default (explicit config override required for local `http://localhost` test registries); validates JSON lines strictly.
  - **Edge Cases:** Crate names of 1, 2, 3, and 4+ chars; case normalization (`{prefix}` vs `{lowerprefix}`); `304 Not Modified`.
  - **Testing:** Mock sparse HTTP registry server tests verifying `If-None-Match` and prefix routing.
  - **Acceptance Criteria:** Passes Cargo sparse registry protocol test suite.

- **`FEAT-REG-002` — Replaceable `RegistryBackend` & Alternative/Vendor Registries** `[Cargo Parity]` + `[WOLFRS Innovation]` | **P1** | **Beta**
  - **Description:** Trait-based registry backend supporting sparse HTTP, legacy Git indices (`gix`), local directory/vendor sources, and enterprise registries with `[source]` replacement.
  - **User Benefit:** Works seamlessly in corporate intranets and air-gapped environments.
  - **Technical Behavior:** `RegistryBackend` async trait decouples resolver/downloader from transport.
  - **Implementation Requirements:** `wolfrs-registry`, `gix`.
  - **Dependencies:** `FEAT-REG-001`, `FEAT-CFG-001`.
  - **Security/Perf:** Enforces scope isolation—never silently falls back from a configured private registry to `crates.io` (prevents dependency confusion).
  - **Edge Cases:** `auth-required = true` registries, custom TLS root CAs via `rustls-platform-verifier`.
  - **Testing:** Integration tests with local Git index, local directory vendor, and auth-protected mock HTTP registry.
  - **Acceptance Criteria:** Dependency confusion test confirms private crate lookup failure never queries `crates.io`.

- **`FEAT-REG-003` — Publish, Yank, Search, Info, & Credential Providers** `[Cargo Parity]` | **P2** | **v1.0**
  - **Description:** Support `wolfrs publish`, `search`, `info`, and Cargo credential providers (OS keychain, `cargo:token`, OIDC Trusted Publishing compatibility).
  - **User Benefit:** Complete package lifecycle without dropping back to `cargo` for publishing.
  - **Technical Behavior:** Implements `crates.io` v1 web API endpoints (`PUT /api/v1/crates/new`, search, metadata).
  - **Implementation Requirements:** `wolfrs-registry`, `wolfrs-config`, `wolfrs-store`.
  - **Dependencies:** `FEAT-REG-001`, `FEAT-MAN-001`.
  - **Security/Perf:** Tokens stored with `0o600` perms / OS keychain; redacted from all logs/traces.
  - **Edge Cases:** Publish dry-run, verification build before upload, rate-limit `429` messages.
  - **Testing:** Mock `crates.io` publish API integration tests.
  - **Acceptance Criteria:** Packages created and published pass Cargo verification.

### 7. Download Engine

- **`FEAT-DL-001` — Bounded HTTP/2 Single-Flight Streaming Downloader** `[WOLFRS Innovation]` | **P0** | **MVP**
  - **Description:** Async HTTP/2 download pool with single-flight request deduplication, jittered exponential backoff, `Retry-After` handling, and streaming SHA-256 + BLAKE3 hashing.
  - **User Benefit:** Eliminates duplicate crate downloads, avoids CDN throttling, and maximizes connection reuse.
  - **Technical Behavior:** `tokio::sync::Semaphore` bounds active streams; in-flight map (`HashMap<DownloadKey, watch::Receiver<...>>`) deduplicates concurrent requests; streams directly to temp file while hashing.
  - **Implementation Requirements:** `wolfrs-download`, `reqwest`, `rustls`, `tokio`, `sha2`, `blake3`.
  - **Dependencies:** `FEAT-REG-001`.
  - **Security/Perf:** Rejects redirects to downgrade `https://` -> `http://`; aborts immediately on SHA-256 mismatch before committing temp file.
  - **Edge Cases:** Partial/truncated responses, HTTP 429/503, Ctrl-C cancellation cleaning up `.part` files.
  - **Testing:** Chaos/fault-injection HTTP tests (dropped connections, corrupted bytes, 429 retries, 50 concurrent duplicate callers).
  - **Acceptance Criteria:** 50 concurrent requests for same crate trigger exactly 1 HTTP GET; corrupted byte flips fail with `IntegrityError`.

- **`FEAT-DL-002` — Bandwidth Shaping & HTTP Range Resume** `[WOLFRS Innovation]` | **P2** | **v1.0**
  - **Description:** Optional `--max-bandwidth <RATE>` token-bucket throttling and `Range` resume for interrupted large downloads (>1 MiB) when `Accept-Ranges: bytes` + `ETag` match.
  - **User Benefit:** Keeps shared office/CI links responsive and avoids re-downloading huge SDK crates on flaky networks.
  - **Technical Behavior:** Resumes `.part` file only if `If-Match` `ETag` matches; restarts cleanly from byte 0 on `200 OK`.
  - **Implementation Requirements:** `wolfrs-download`.
  - **Dependencies:** `FEAT-DL-001`.
  - **Security/Perf:** Re-hashes entire resumed file from offset 0 before verification so partial disk tampering cannot bypass SHA-256.
  - **Edge Cases:** Server ignores `Range` and returns `200 OK`; server returns `412 Precondition Failed`.
  - **Testing:** Mock HTTP server tests for `206 Partial Content` and `412` fallback.
  - **Acceptance Criteria:** Interrupted transfer resumes and passes full SHA-256 validation.

### 8. Package Storage

- **`FEAT-STORE-001` — Content-Addressed Global Store (`wolfrs-store`)** `[WOLFRS Innovation]` | **P0** | **MVP**
  - **Description:** Global immutable CAS keyed by BLAKE3 file digests and SHA-256 `.crate` archives, indexed in SQLite WAL with `std::fs::File::lock` concurrency safety.
  - **User Benefit:** Zero redundant downloads or source extractions across projects; rapid integrity verification.
  - **Technical Behavior:** Extracts `.crate` into confined staging dir via `cap-std`, hashes files with BLAKE3, stores read-only blobs (`0o444`), atomically commits SQLite manifest record.
  - **Implementation Requirements:** `wolfrs-store`, `blake3`, `sha2`, `rusqlite`, `cap-std`, `tar`, `flate2`.
  - **Dependencies:** `FEAT-DL-001`.
  - **Security/Perf:** Path traversal, absolute paths, Windows reserved names, and symlinks inside `.crate` archives are rejected outright; decompression bomb size limits enforced.
  - **Edge Cases:** Parallel `wolfrs` invocations extracting the exact same crate; Windows Defender `ERROR_SHARING_VIOLATION` transient retry.
  - **Testing:** Malicious `.crate` fuzz/security suite (`../`, symlink pivot, zip-bomb) + multi-process locking stress test.
  - **Acceptance Criteria:** Zero symlink or path escape under `cargo-fuzz` and security test suite; multi-process concurrent extract leaves consistent store.

- **`FEAT-STORE-002` — Store Garbage Collection & Integrity Scrubbing (`wolfrs cache`)** `[WOLFRS Innovation]` | **P1** | **Beta**
  - **Description:** Reference-counted GC pruning unreferenced blobs/archives by age/size quota, plus BLAKE3 corruption scrubbing (`wolfrs cache verify`).
  - **User Benefit:** Keeps disk usage bounded cleanly without corrupting active builds.
  - **Technical Behavior:** Acquires exclusive GC lease lock; marks active project leases + recent packages; sweeps unreferenced blobs atomically.
  - **Implementation Requirements:** `wolfrs-store`, `rusqlite`, `rayon`.
  - **Dependencies:** `FEAT-STORE-001`.
  - **Security/Perf:** Detects bit-rot or manual edits in read-only CAS blobs and quarantines/re-fetches corrupted entries.
  - **Edge Cases:** Active build running concurrently during `wolfrs cache gc`.
  - **Testing:** Concurrent build + GC integration test; bit-flip corruption detection test.
  - **Acceptance Criteria:** GC never deletes blobs held by an active lease; `verify` flags 100% of injected byte corruptions.

### 9. Installation Engine

- **`FEAT-INST-001` — Zero-Copy / Hardlink Materialization Backends** `[WOLFRS Innovation]` | **P0** | **MVP**
  - **Description:** Materialize verified packages from `wolfrs-store` into Cargo-compatible source/vendor directories using OS-optimal primitives (`clonefile` on macOS APFS, `hardlink` on Linux/Windows, `copy` cross-device fallback).
  - **User Benefit:** Near-instant warm installs and minimal disk duplication across multiple repositories.
  - **Technical Behavior:** Detects filesystem capability once per mount/volume; handles Windows NTFS 1024-hardlink ceiling (`ERROR_TOO_MANY_LINKS`) by transparently cloning a shard or copying.
  - **Implementation Requirements:** `wolfrs-store`.
  - **Dependencies:** `FEAT-STORE-001`.
  - **Security/Perf:** Hardlinked blobs remain read-only (`0o444` on Unix) so accidental project edits cannot corrupt global CAS across other workspaces (on `clonefile`, CoW isolates writes automatically).
  - **Edge Cases:** Cross-mount/cross-drive `~/.wolfrs` vs project workspace; FAT32/exFAT without hardlink support.
  - **Testing:** Cross-platform filesystem backend unit/integration tests + NTFS link-limit simulation test.
  - **Acceptance Criteria:** Warm `wolfrs install --project` succeeds across same-device and cross-device paths on Windows, Linux, macOS.

- **`FEAT-INST-002` — Binary Executable Installation (`wolfrs install <crate>` / `uninstall`)** `[Cargo Parity]` | **P1** | **Beta**
  - **Description:** Build and install binary targets into `~/.wolfrs/bin` / `$CARGO_HOME/bin` with metadata tracking.
  - **User Benefit:** Drop-in replacement for `cargo install`.
  - **Technical Behavior:** Enforces `--locked` option cleanly and respects `wolfrs-security` trust policy before building.
  - **Implementation Requirements:** `wolfrs-build`, `wolfrs-store`, `wolfrs-security`.
  - **Dependencies:** `FEAT-BUILD-001`.
  - **Security/Perf:** Blocks untrusted `build.rs` in `Strict` mode before binary compilation.
  - **Edge Cases:** Replacing running `wolfrs` or active binary on Windows (rename-old-then-move pattern).
  - **Testing:** Integration test installing/uninstalling a local fixture binary crate.
  - **Acceptance Criteria:** Installed binary runs cleanly and `uninstall` removes binary + metadata cleanly.

### 10. Lockfile

- **`FEAT-LOCK-001` — `Cargo.lock` v3 & v4 Full Compatibility** `[Cargo Parity]` | **P0** | **MVP**
  - **Description:** Lossless deterministic read/write support for `Cargo.lock` format versions 3 and 4.
  - **User Benefit:** Teams can mix `wolfrs` and `cargo` in the same repository without lockfile churn.
  - **Technical Behavior:** Preserves lockfile version unless bumped explicitly; writes canonical sorted package entries, `source`, and `checksum`.
  - **Implementation Requirements:** `wolfrs-manifest`.
  - **Dependencies:** `FEAT-MAN-001`.
  - **Security/Perf:** Never silently drops `checksum` fields or modifies `source` URLs; rejects tampered lockfiles with checksum mismatches against index when online/cached.
  - **Edge Cases:** Legacy v1/v2 lockfiles (read + upgrade notice), workspace members without `checksum`.
  - **Testing:** Byte-for-byte deterministic serialization tests against real `Cargo.lock` v3 and v4 fixtures.
  - **Acceptance Criteria:** Running `cargo check --locked` on a `wolfrs`-generated `Cargo.lock` succeeds without diff.

### 11. Build Orchestration

- **`FEAT-BUILD-001` — Stage 1: Cargo-Compatible Build Delegation** `[Cargo Parity]` | **P0** | **MVP**
  - **Description:** Orchestrate `build`, `check`, `run`, `test`, `bench`, `doc`, `fix`, `clean` by pre-resolving/hydrating dependencies via `wolfrs-store` and delegating compilation to `cargo` with controlled environment/linker/offline flags.
  - **User Benefit:** Immediate 100% compatibility with every Rust project, `build.rs`, proc-macro, and cross-compile target from MVP day one.
  - **Technical Behavior:** Uses hydrated local source replacement config so `cargo` builds completely offline using `wolfrs-store`-verified crates.
  - **Implementation Requirements:** `wolfrs-build`, `wolfrs-store`, `wolfrs-security`.
  - **Dependencies:** `FEAT-INST-001`, `FEAT-LOCK-001`, `FEAT-SEC-001`.
  - **Security/Perf:** Enforces trust policy gate *before* invoking `cargo`; configures `rust-lld` / user-chosen linker cleanly.
  - **Edge Cases:** Workspaces with custom `.cargo/config.toml` `[source]` overrides; IDE `CARGO_TARGET_DIR` locking.
  - **Testing:** E2E compatibility tests building real-world crates (`ripgrep`, `serde`, `tokio` examples).
  - **Acceptance Criteria:** Zero spurious network calls from delegated `cargo` when `wolfrs` owns fetching.

- **`FEAT-BUILD-002` — Linker Auto-Selection (`rust-lld`, `mold`, `wild`)** `[WOLFRS Innovation]` | **P1** | **Beta**
  - **Description:** Declarative `[build] linker = "auto" | "lld" | "mold" | "wild" | "system"` configuration with verified absolute-path resolution.
  - **User Benefit:** Faster debug linking without manual `.cargo/config.toml` boilerplate.
  - **Technical Behavior:** Defaults to `rust-lld` / platform default; probes `mold`/`wild` safely via trusted system directories (`PATH` excluding `.`) on Linux.
  - **Implementation Requirements:** `wolfrs-build`, `wolfrs-config`.
  - **Dependencies:** `FEAT-BUILD-001`.
  - **Security/Perf:** Never executes a linker binary from the current working directory.
  - **Edge Cases:** `wild` LTO fallback—falls back to `rust-lld`/`mold` automatically on `lto = "fat"`/`"thin"` unless forced.
  - **Testing:** Linker detection unit tests + Linux integration test if `lld`/`mold` installed.
  - **Acceptance Criteria:** `wolfrs doctor` reports resolved linker path and version accurately.

- **`FEAT-BUILD-003` — Stage 3: Independent `rustc` Pipelined DAG Backend (Opt-In -> Default)** `[WOLFRS Innovation]` | **P2** | **v1.0**
  - **Description:** Native unit graph builder invoking `rustc` directly with `.rmeta` pipelined scheduling, `build.rs` execution, `dep-info` tracking, and `wolfrs-cache` integration.
  - **User Benefit:** Unlocks fine-grained critical-path scheduling, OS-sandboxed `build.rs`/`proc-macro` execution, and native artifact caching.
  - **Technical Behavior:** Computes `Unit` DAG via `petgraph`, spawns `.rmeta` metadata emission early, parses `cargo::` stdout directives from `build.rs`, manages `OUT_DIR`.
  - **Implementation Requirements:** `wolfrs-build`, `wolfrs-cache`, `wolfrs-security`, `petgraph`.
  - **Dependencies:** `FEAT-PILOT-001`, `FEAT-CACHE-001`, `FEAT-SEC-002`.
  - **Security/Perf:** Runs untrusted `build.rs` and `proc-macro` `rustc` invocations inside OS sandboxes.
  - **Edge Cases:** `cargo::rerun-if-changed`, `links` native lib propagation, `CARGO_*` env vars expected by `build.rs`.
  - **Testing:** Differential build parity suite comparing Stage 1 Cargo output vs. Stage 3 native `rustc` output across 50+ diverse crates.
  - **Acceptance Criteria:** Opt-in `--experimental-native-build` passes 100% of parity suite before graduating to default.

### 12. WolfPilot Resource Controller

- **`FEAT-PILOT-001` — Adaptive Resource & Jobserver Controller (`WolfPilot`)** `[WOLFRS Innovation]` | **P1** | **Beta**
  - **Description:** Adaptive compilation scheduler monitoring live RAM, swap pressure, CPU load, and per-crate RSS via `sysinfo`, dynamically adjusting jobserver concurrency tokens across `fast`, `balanced`, and `low-resource` profiles.
  - **User Benefit:** Prevents OOM kills, laptop UI freezes, and swap thrashing during heavy Rust builds while prioritizing critical-path crates.
  - **Technical Behavior:** Lightweight wrapper/coordinator over Cargo's own GNU `make` jobserver (WOLFRS does not host one; the `jobserver` crate exposes no safe way to publish a client's auth string). When free RAM drops below profile threshold or active `rustc` RSS exceeds budget, `WolfPilot` withholds admission slots (a finished compiler keeps its slot for a drain window) until memory pressure subsides. Records per-crate peak RSS in SQLite to anticipate memory-heavy units (LTO, large generics).
  - **Implementation Requirements:** `wolfrs-build`, `sysinfo`, `jobserver`, `petgraph`, `rusqlite`.
  - **Dependencies:** `FEAT-BUILD-001`.
  - **Security/Perf:** Monitoring loop runs with minimal targeted `sysinfo::RefreshKind` polling (250–500 ms) to keep overhead <1% CPU.
  - **Edge Cases:** Container cgroup memory limits (`memory.max` on Linux Docker/CI) where host RAM > container quota -> `WolfPilot` must read cgroup v1/v2 limits!
  - **Testing:** Synthetic memory-pressure benchmark + cgroup limit unit tests + reproducible `benches/` comparison against static `-j`.
  - **Acceptance Criteria:** Under constrained RAM (e.g., 4 GB cgroup limit on heavy workspace), `low-resource`/`balanced` completes without OOM kill.

### 13. Compilation Caching

- **`FEAT-CACHE-001` — Separated `build-dir` & Deterministic Local Artifact Cache** `[WOLFRS Innovation]` | **P2** | **v1.0**
  - **Description:** Separates final `target-dir` from intermediate `build-dir` and caches deterministic compilation outputs (`.rmeta`, `.rlib`, `.d`) for immutable registry crates (disabling `-C incremental` on immutable dependencies).
  - **User Benefit:** Dramatically speeds up clean/CI/cross-branch builds of shared dependencies without `sccache`'s `CARGO_INCREMENTAL=1` conflict.
  - **Technical Behavior:** Keys artifacts by BLAKE3 hash of (`rustc -Vv` commit, host/target triple, profile, flags, env vars, source BLAKE3, dependency ABI hashes). Also supports `sccache` interop in Stage 2.
  - **Implementation Requirements:** `wolfrs-cache`, `blake3`, `rusqlite`.
  - **Dependencies:** `FEAT-BUILD-003` (or Stage 2 `RUSTC_WRAPPER` prototype).
  - **Security/Perf:** Verifies BLAKE3 integrity on every cache restore; never caches workspace mutable crates globally unless deterministic inputs match.
  - **Edge Cases:** `build.rs` non-determinism (only cache when `build.rs` absent or verified pure/hermetic); absolute paths in debuginfo (`--remap-path-prefix`).
  - **Testing:** Reproducible build tests across two distinct workspace directory paths verifying cache hits + identical test passes.
  - **Acceptance Criteria:** Zero false cache hits across flag/feature/rustc-version mutations.

- **`FEAT-CACHE-002` — Authenticated Remote Artifact Cache Protocol** `[WOLFRS Innovation]` | **P3** | **Future**
  - **Description:** Optional HTTP/S3-compatible remote artifact cache with cryptographic signature/HMAC verification against cache poisoning.
  - **User Benefit:** Shared team/CI artifact caching without trusting unauthenticated blobs.
  - **Technical Behavior:** Signs cache manifests with team key/OIDC token; verifies signature + BLAKE3 before restoring.
  - **Implementation Requirements:** `wolfrs-cache`, `wolfrs-download`, `wolfrs-security`.
  - **Dependencies:** `FEAT-CACHE-001`.
  - **Security/Perf:** Rejects unsigned or mismatched entries under `Trusted`/`Strict` policies.
  - **Edge Cases:** Network timeouts fall back seamlessly to local compilation.
  - **Testing:** Mock remote cache poisoning injection tests.
  - **Acceptance Criteria:** Tampered remote `.rlib` is rejected and compiled locally cleanly.

### 14. Security and Trust Policies

- **`FEAT-SEC-001` — Explicit Trust Policy Engine (`Default`, `Trusted`, `Strict`, `Custom`)** `[WOLFRS Innovation]` | **P0** | **MVP** (Policy gate) / **P1** (Full allowlists)
  - **Description:** Policy engine evaluating every dependency and workspace build against explicit rules for registries, checksums, advisories, licenses, and `build.rs`/`proc-macro` execution.
  - **User Benefit:** Eliminates silent arbitrary code execution from unvetted dependencies.
  - **Technical Behavior:**
    - `Default`: Mandatory SHA-256 + `cap-std` tar safety + single-registry scoping; warns on RustSec advisories and newly added `build.rs`/`proc-macro` crates.
    - `Trusted`: Requires `--locked` semantics; fails on High/Critical RustSec advisories; permits `build.rs`/`proc-macro` only for allowlisted (`[security.trusted]`) crates or inside OS sandbox.
    - `Strict`: Fails on *any* RustSec advisory, yanked crate, unpinned Git dep, or banned license; blocks unapproved `build.rs`/`proc-macro` and enforces network-disabled OS sandbox.
    - `Custom`: Fine-grained TOML policy (`wolfrs-policy.toml`) with per-crate capabilities (`allow_network`, `allow_env`, `allow_exec`) and SPDX license expressions.
  - **Implementation Requirements:** `wolfrs-security`, `wolfrs-manifest`, `wolfrs-diagnostics`.
  - **Dependencies:** `FEAT-MAN-001`, `FEAT-STORE-001`.
  - **Security/Perf:** Policy check adds negligible (<10 ms) pre-build latency.
  - **Edge Cases:** Workspace own `build.rs` vs. third-party registry `build.rs`; `cargo check` / IDE expansion triggering proc-macros.
  - **Testing:** Policy matrix tests verifying each of the 4 policies blocks/allows expected scenarios.
  - **Acceptance Criteria:** Under `Strict`, compiling a fixture with an unapproved `build.rs` aborts before any child code executes.

- **`FEAT-SEC-002` — OS-Level Build-Time Sandboxing (`build.rs` & `proc-macro`)** `[WOLFRS Innovation]` | **P2** | **v1.0**
  - **Description:** Isolates `build.rs` execution and `proc-macro`-loading `rustc` processes using OS primitives: Landlock + `seccomp-bpf` (Linux), Seatbelt (macOS), Job Objects + Restricted Token/AppContainer (Windows).
  - **User Benefit:** Prevents malicious or compromised build scripts and procedural macros from reading `~/.ssh`/`~/.aws` or exfiltrating secrets over the network.
  - **Technical Behavior:** Grants read-only access to toolchain sysroot + crate source + `wolfrs-store` deps, read-write access strictly to `OUT_DIR` / temp dir, and blocks outbound network sockets (`AF_INET`/`AF_INET6`) unless explicitly granted in `Custom` policy.
  - **Implementation Requirements:** `wolfrs-security`, `wolfrs-build`.
  - **Dependencies:** `FEAT-SEC-001`.
  - **Security/Perf:** Kernel-enforced; zero VM boot overhead. Fail-closed on `Strict` if kernel lacks Landlock (<5.13); explicit diagnostic warning + fallback option on `Default`.
  - **Edge Cases:** Build scripts invoking C compilers (`cc`) or `pkg-config` (need read access to system headers/tools); macOS SIP paths.
  - **Testing:** Red-team fixture crates attempting `TcpStream::connect`, reading `$HOME/.ssh/id_rsa`, or writing outside `OUT_DIR` must fail inside sandbox on Linux, macOS, and Windows.
  - **Acceptance Criteria:** Red-team exfiltration fixtures blocked with zero secret leakage on all three OS families.

- **`FEAT-SEC-003` — Integrated RustSec & License Auditing (`wolfrs audit`)** `[Ecosystem Integration]` | **P1** | **Beta**
  - **Description:** Native RustSec advisory database sync, lockfile vulnerability matching, yanked-crate detection, and SPDX license checking.
  - **User Benefit:** Replaces separate `cargo-audit` + `cargo-deny` setup with one built-in command and pre-build policy gate.
  - **Technical Behavior:** Caches `rustsec/advisory-db` locally in `~/.wolfrs/advisories/` with ETag/Git incremental updates; evaluates `Cargo.lock` + `Cargo.toml` licenses.
  - **Implementation Requirements:** `wolfrs-security`, `wolfrs-registry`, `wolfrs-manifest`.
  - **Dependencies:** `FEAT-LOCK-001`, `FEAT-SEC-001`.
  - **Security/Perf:** Supports `--offline --no-fetch` in air-gapped CI.
  - **Edge Cases:** Advisory ignore lists with expiration dates; dual-licensed SPDX expressions (`MIT OR Apache-2.0` vs `GPL-3.0`).
  - **Testing:** Fixture lockfiles containing known historical RustSec CVEs and license violations.
  - **Acceptance Criteria:** Matches `cargo-audit` detection accuracy on known test fixtures.

- **`FEAT-SEC-004` — Provenance & Sigstore Verification Hooks** `[WOLFRS Innovation]` | **P3** | **Future**
  - **Description:** Verify OIDC/Sigstore build provenance attestations alongside `crates.io` Trusted Publishing metadata as ecosystem standards finalize.
  - **User Benefit:** Cryptographically ties published `.crate` tarballs back to source Git repositories and CI workflows.
  - **Technical Behavior:** Pluggable `ProvenanceVerifier` trait in `wolfrs-security`.
  - **Implementation Requirements:** `wolfrs-security`, `wolfrs-registry`.
  - **Dependencies:** `FEAT-SEC-001`, `FEAT-REG-003`.
  - **Security/Perf:** Optional enforcement in `Custom`/`Strict` policy once `crates.io` exposes attestation endpoints.
  - **Edge Cases:** Older crates published before Trusted Publishing adoption.
  - **Testing:** Mock Sigstore bundle verification tests.
  - **Acceptance Criteria:** Verifies valid OIDC bundle and rejects tampered repository claim.

### 15. Workspace Management

- **`FEAT-WS-001` — Full Cargo Workspace Discovery & Inheritance** `[Cargo Parity]` | **P0** | **MVP**
  - **Description:** Discover `[workspace]` members, globs, `exclude`, `[workspace.dependencies]`, `[workspace.package]`, `[workspace.lints]`, and `default-members`.
  - **User Benefit:** Seamless support for monorepos and multi-crate workspaces.
  - **Technical Behavior:** Computes unified workspace lockfile and validates member path uniqueness.
  - **Implementation Requirements:** `wolfrs-manifest`.
  - **Dependencies:** `FEAT-MAN-001`.
  - **Security/Perf:** Rejects symlinked workspace members escaping workspace root under `Strict` mode.
  - **Edge Cases:** Virtual manifests (no `[package]` in root `Cargo.toml`), nested excluded sub-workspaces.
  - **Testing:** Monorepo fixture tests including virtual manifests and `workspace = true` inheritance.
  - **Acceptance Criteria:** `wolfrs metadata` and `wolfrs tree` match `cargo` on complex workspaces.

### 16. Testing Integration

- **`FEAT-TEST-001` — Unified Test Execution & Optional `nextest` Isolation** `[Cargo Parity]` + `[Ecosystem Integration]` | **P0** (Cargo parity) / **P1** (`nextest` runner) | **MVP / Beta**
  - **Description:** Run unit, integration, and doc tests via `wolfrs test`; auto-integrate `cargo-nextest` (process-per-test) when `--runner nextest` is enabled, keeping `cargo test --doc` for doctests.
  - **User Benefit:** Fast isolated test execution with JUnit XML CI reports without losing doctest coverage.
  - **Technical Behavior:** Honors `WolfPilot` concurrency budgets during test compilation and execution.
  - **Implementation Requirements:** `wolfrs-build`, `wolfrs-diagnostics`.
  - **Dependencies:** `FEAT-BUILD-001`.
  - **Security/Perf:** Applies trust policy to test build/proc-macro compilation.
  - **Edge Cases:** Test binaries requiring environment variables or specific working directories (`CARGO_MANIFEST_DIR`).
  - **Testing:** Integration tests verifying unit, integration, and doc tests all report accurately.
  - **Acceptance Criteria:** Exit codes distinguish test failures (`1`) from build failures (`6`).

### 17. Clippy Integration

- **`FEAT-LINT-001` — Integrated `wolfrs clippy`** `[Ecosystem Integration]` | **P1** | **Beta**
  - **Description:** Execute `clippy-driver` lints respecting `wolfrs` config, workspace lints, and `WolfPilot` scheduling.
  - **User Benefit:** Built-in linting workflow consistent with `wolfrs build` and `wolfrs fmt`.
  - **Technical Behavior:** Invokes toolchain `clippy` with `--message-format` bridging.
  - **Implementation Requirements:** `wolfrs-build`, `wolfrs-diagnostics`.
  - **Dependencies:** `FEAT-BUILD-001`.
  - **Security/Perf:** Shares check/rmeta cache keys where safe; enforces trust policy.
  - **Edge Cases:** Passing `-D warnings` after `--`.
  - **Testing:** Fixture workspace with intentional clippy lint verifying non-zero exit with `-D warnings`.
  - **Acceptance Criteria:** Output and exit code match `cargo clippy`.

### 18. Rustfmt Integration

- **`FEAT-FMT-001` — Integrated `wolfrs fmt`** `[Ecosystem Integration]` | **P1** | **Beta**
  - **Description:** Format workspace packages using `rustfmt` with `--check` support for CI.
  - **User Benefit:** Consistent formatting command in unified CLI.
  - **Technical Behavior:** Resolves workspace member entrypoints and delegates to toolchain `rustfmt`.
  - **Implementation Requirements:** `wolfrs-build`, `wolfrs-manifest`.
  - **Dependencies:** `FEAT-WS-001`.
  - **Security/Perf:** Zero network/build-script execution required.
  - **Edge Cases:** `rustfmt.toml` / `.rustfmt.toml` discovery, edition mismatch.
  - **Testing:** Formatting diff test under `--check`.
  - **Acceptance Criteria:** `--check` exits `1` on unformatted files and `0` on formatted files.

### 19. Documentation Integration

- **`FEAT-DOC-001` — Integrated `wolfrs doc`** `[Cargo Parity]` | **P1** | **Beta**
  - **Description:** Build crate and dependency HTML docs via `rustdoc` with `--open` and `--no-deps`.
  - **User Benefit:** Parity with `cargo doc` while leveraging `wolfrs-store` hydrated sources.
  - **Technical Behavior:** Passes `RUSTDOCFLAGS` and respects `WolfPilot` job limits.
  - **Implementation Requirements:** `wolfrs-build`.
  - **Dependencies:** `FEAT-BUILD-001`.
  - **Security/Perf:** `rustdoc` builds still compile proc-macros/build scripts -> trust policy enforced.
  - **Edge Cases:** Headless CI `--open` graceful error/warning.
  - **Testing:** Integration test generating docs for workspace fixture.
  - **Acceptance Criteria:** Generates valid `index.html` and passes doc-link checks.

### 20. Diagnostics

- **`FEAT-DIAG-001` — Actionable PubGrub, Health (`doctor`), and Bottleneck (`analyze`) Diagnostics** `[WOLFRS Innovation]` | **P0** (Error rendering) / **P1** (`doctor`) / **P2** (`analyze`) | **MVP / Beta / v1.0**
  - **Description:** Unified diagnostic engine rendering human-readable PubGrub conflict explanations, `wolfrs doctor` environment checks, and `wolfrs analyze` build critical-path/memory reports.
  - **User Benefit:** Turns cryptic solver/build slowdowns into concrete fixes.
  - **Technical Behavior:** Collects per-unit timings, RSS peaks, cache hit/miss reasons, and dependency DAG depth in SQLite.
  - **Implementation Requirements:** `wolfrs-diagnostics`, `wolfrs-resolver`, `wolfrs-build`.
  - **Dependencies:** `FEAT-RES-001`.
  - **Security/Perf:** Never prints secret tokens or full sensitive user env dumps in diagnostics.
  - **Edge Cases:** Non-TTY piped output disables ANSI escape codes cleanly.
  - **Testing:** Snapshot tests for PubGrub conflict messages and `doctor` output.
  - **Acceptance Criteria:** `wolfrs doctor` identifies missing `rustfmt`, broken TLS certs, or cross-device store warning accurately.

### 21. Cross-Compilation

- **`FEAT-CROSS-001` — Target-Triple Aware Resolution & Cross-Build Orchestration** `[Cargo Parity]` | **P1** | **Beta**
  - **Description:** Resolve platform-specific `[target.<cfg>.dependencies]`, split host vs. target features (Resolver v2/v3), and orchestrate cross-target builds (`--target <TRIPLE>`).
  - **User Benefit:** Reliable cross-compilation (e.g., Linux x86_64 -> ARM64 or Windows/macOS targets).
  - **Technical Behavior:** Evaluates `cfg(...)` expressions via `cargo-platform`-compatible evaluator; respects `[target.<triple>]` linker and runner configs.
  - **Implementation Requirements:** `wolfrs-resolver`, `wolfrs-build`, `wolfrs-config`.
  - **Dependencies:** `FEAT-RES-001`, `FEAT-BUILD-001`.
  - **Security/Perf:** Keys `wolfrs-cache` strictly by `(host_triple, target_triple)`.
  - **Edge Cases:** Missing `rustup` target stdlib (`rustup target add` remediation hint).
  - **Testing:** Target-specific `cfg(...)` resolution tests + cross-check CI matrix test.
  - **Acceptance Criteria:** `wolfrs check --target aarch64-unknown-linux-gnu` resolves and checks target-only dependencies accurately.

### 22. Offline Mode

- **`FEAT-OFF-001` — Deterministic `--offline` & `--frozen` Operation** `[Cargo Parity]` | **P0** | **MVP**
  - **Description:** Guarantee zero network sockets or DNS lookups under `--offline` / `--frozen`, resolving strictly from cached sparse indices, `wolfrs-store`, and `Cargo.lock`.
  - **User Benefit:** Essential for air-gapped environments, planes, and hermetically sealed CI builds.
  - **Technical Behavior:** Replaces live registry transport with read-only local cache backend; `--frozen` implies `--locked --offline`.
  - **Implementation Requirements:** `wolfrs-registry`, `wolfrs-store`, `wolfrs-download`.
  - **Dependencies:** `FEAT-REG-001`, `FEAT-STORE-001`.
  - **Security/Perf:** Verifies SHA-256/BLAKE3 checksums even offline to catch local cache tampering.
  - **Edge Cases:** Missing uncached transitive crate returns clear offline missing-artifact error naming the crate.
  - **Testing:** Network-isolated integration tests (`http` disabled) verifying warm build passes 100% offline.
  - **Acceptance Criteria:** Zero outbound network attempts under `--offline`.

### 23. Configuration

- **`FEAT-CFG-001` — Cargo-Compatible Hierarchical Configuration + `wolfrs.toml`** `[Cargo Parity]` + `[WOLFRS Innovation]` | **P0** | **MVP**
  - **Description:** Merge CLI flags -> `WOLFRS_*` / `CARGO_*` env vars -> project `.wolfrs/config.toml` & `.cargo/config.toml` -> user `~/.wolfrs/config.toml` & `$CARGO_HOME/config.toml` -> defaults.
  - **User Benefit:** Drop-in support for existing `.cargo/config.toml` mirrors, linkers, and build flags.
  - **Technical Behavior:** Exposes `wolfrs config get/list --show-origin` for debugging precedence.
  - **Implementation Requirements:** `wolfrs-config`.
  - **Dependencies:** `wolfrs-core`.
  - **Security/Perf:** Untrusted project-local `.wolfrs/config.toml` cannot weaken a user/CI-enforced `Strict` trust policy or override trusted CA roots without explicit consent.
  - **Edge Cases:** Conflicting `.cargo/config.toml` vs `.wolfrs/config.toml` keys; array merging vs scalar replacement.
  - **Testing:** Precedence matrix unit tests across all 5 layers.
  - **Acceptance Criteria:** Project config cannot downgrade CLI `--trust-policy strict`.

### 24. Self-Update

- **`FEAT-SELF-001` — Cryptographically Verified `wolfrs self update`** `[WOLFRS Innovation]` | **P2** | **v1.0**
  - **Description:** Download, verify SHA-256 + release signature, and atomically swap the `wolfrs` executable.
  - **User Benefit:** Effortless upgrades without external package manager lag.
  - **Technical Behavior:** Downloads release manifest + signature, verifies before staging, handles Windows executable replacement via rename-old + spawn-cleanup/next-run purge.
  - **Implementation Requirements:** `wolfrs-cli`, `wolfrs-download`, `wolfrs-security`.
  - **Dependencies:** `FEAT-DL-001`, `FEAT-SEC-001`.
  - **Security/Perf:** Mandatory signature verification; refuses unsigned downgrades.
  - **Edge Cases:** `wolfrs` installed via system package manager (Homebrew/Scoop/apt) -> detects read-only/managed install and advises appropriate package manager command.
  - **Testing:** Mock release server test verifying signature failure aborts swap.
  - **Acceptance Criteria:** Tampered binary fails signature verification and leaves original binary intact.

### 25. Telemetry and Privacy

- **`FEAT-TEL-001` — Zero-Upload Local-First Performance Telemetry** `[WOLFRS Innovation]` | **P1** | **Beta**
  - **Description:** Store local build timings, crate peak RSS, and cache hit metrics strictly on-disk (`~/.wolfrs/telemetry/`) to power `WolfPilot` and `wolfrs analyze`—with **zero** remote telemetry/phone-home by default.
  - **User Benefit:** Smarter adaptive scheduling and build profiling with complete developer privacy.
  - **Technical Behavior:** Local SQLite DB capped by retention size; `--no-telemetry` / `telemetry.local = false` disables local recording.
  - **Implementation Requirements:** `wolfrs-build`, `wolfrs-diagnostics`, `rusqlite`.
  - **Dependencies:** `FEAT-PILOT-001`.
  - **Security/Perf:** Scrubs project paths/env values if user explicitly exports an anonymized bug-report bundle.
  - **Edge Cases:** Read-only `$HOME` on ephemeral CI runners degrades silently without failing builds.
  - **Testing:** Network monitor test confirming zero outbound telemetry connections.
  - **Acceptance Criteria:** Zero external network packets emitted for telemetry across all commands.

### 26. CI Integration

- **`FEAT-CI-001` — CI-Aware Defaults & `--ci` Mode** `[WOLFRS Innovation]` | **P1** | **Beta**
  - **Description:** Auto-detect CI environments (`CI=true`, `GITHUB_ACTIONS`, `GITLAB_CI`) or explicit `--ci` flag to enable `--locked` safety, non-interactive prompts, cgroup-aware `WolfPilot`, and optional JUnit/JSON summaries.
  - **User Benefit:** Prevents accidental lockfile drift and hung interactive prompts in CI pipelines.
  - **Technical Behavior:** Fails fast on missing lockfiles or unapproved policy prompts in non-TTY CI environments.
  - **Implementation Requirements:** `wolfrs-cli`, `wolfrs-config`, `wolfrs-diagnostics`.
  - **Dependencies:** `FEAT-CFG-001`, `FEAT-SEC-001`.
  - **Security/Perf:** Respects container cgroup CPU/RAM quotas automatically.
  - **Edge Cases:** Interactive TTY overrides inside CI debug shells.
  - **Testing:** CI environment simulation tests (`CI=true`, non-TTY stdin).
  - **Acceptance Criteria:** Never hangs waiting for stdin in CI.

### 27. Future Distributed Build Infrastructure

- **`FEAT-DIST-001` — Distributed Compilation & Remote Execution Research Protocol** `[WOLFRS Innovation]` | **P3** | **Future**
  - **Description:** Pluggable remote execution worker protocol for offloading deterministic compilation units (`.rmeta`/`.rlib`) to trusted build clusters, addressing `sccache-dist` sysroot/small-crate overhead lessons.
  - **User Benefit:** Massive workspace CI and monorepo acceleration across build farms.
  - **Technical Behavior:** Schedules only units whose cost exceeds network RTT threshold (`WolfPilot` cost model) against toolchain-verified workers with mutual TLS + signed outputs.
  - **Implementation Requirements:** `wolfrs-build`, `wolfrs-cache`, `wolfrs-security`.
  - **Dependencies:** `FEAT-BUILD-003`, `FEAT-CACHE-002`.
  - **Security/Perf:** Requires mTLS + remote attestation + signed outputs to prevent remote build poisoning.
  - **Edge Cases:** Fallback to local compilation if remote worker drops mid-build.
  - **Testing:** Local multi-process worker harness + latency threshold tests.
  - **Acceptance Criteria:** Deterministic bit-for-bit or ABI-equivalent outputs verified against local builds.

---

## Part III — Feature Priority Summary

| Priority | Release Target | Feature IDs |
| :--- | :--- | :--- |
| **P0 (Essential)** | **MVP** | `FEAT-CLI-001`, `FEAT-PROJ-001`, `FEAT-MAN-001`, `FEAT-DEP-001`, `FEAT-RES-001`, `FEAT-REG-001`, `FEAT-DL-001`, `FEAT-STORE-001`, `FEAT-INST-001`, `FEAT-LOCK-001`, `FEAT-BUILD-001`, `FEAT-SEC-001` (policy gate), `FEAT-WS-001`, `FEAT-TEST-001` (Cargo parity), `FEAT-DIAG-001` (errors), `FEAT-OFF-001`, `FEAT-CFG-001` |
| **P1 (Important)** | **Beta** | `FEAT-CLI-002`, `FEAT-PROJ-002`, `FEAT-MAN-002`, `FEAT-DEP-002`, `FEAT-RES-002`, `FEAT-REG-002`, `FEAT-STORE-002`, `FEAT-INST-002`, `FEAT-BUILD-002`, `FEAT-PILOT-001`, `FEAT-SEC-003`, `FEAT-TEST-001` (`nextest`), `FEAT-LINT-001`, `FEAT-FMT-001`, `FEAT-DOC-001`, `FEAT-DIAG-001` (`doctor`), `FEAT-CROSS-001`, `FEAT-TEL-001`, `FEAT-CI-001` |
| **P2 (Advanced)** | **v1.0** | `FEAT-CLI-003`, `FEAT-REG-003`, `FEAT-DL-002`, `FEAT-BUILD-003`, `FEAT-CACHE-001`, `FEAT-SEC-002`, `FEAT-DIAG-001` (`analyze`), `FEAT-SELF-001` |
| **P3 (Future)** | **Post-v1.0** | `FEAT-CACHE-002`, `FEAT-SEC-004`, `FEAT-DIST-001` |
